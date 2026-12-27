# PowerShell 7 on Windows. Use an absolute path to the candidate binary.
param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Binary).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("pp-junction-" + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
Write-Host "Evidence directory $work"
Push-Location $work
try {
  Get-FileHash -LiteralPath $exe | ConvertTo-Json | Set-Content 'binary.json'
  function Invoke-Pixel([string]$Case, [string[]]$Arguments, [int]$Expected=0) {
    $stdout = "$Case.stdout"
    $stderr = "$Case.stderr"
    $Arguments | ConvertTo-Json | Set-Content "$Case.args.json"
    & $exe @Arguments 1> $stdout 2> $stderr
    $status = $LASTEXITCODE
    Write-Host "$Case exit=$status"
    if ($status -ne $Expected) { throw "$Case expected $Expected but received $status" }
  }
  function Assert-Same([string]$A, [string]$B) {
    if ((Get-FileHash -LiteralPath $A).Hash -ne (Get-FileHash -LiteralPath $B).Hash) {
      throw "Different bytes $A vs $B"
    }
  }
  function Assert-Ids([string[]]$Got, [string[]]$Want) {
    if (($Got -join '|') -cne ($Want -join '|')) { throw "Unexpected list $Got" }
  }
  function Save-Snapshot([string]$Name, [string[]]$Paths) {
    $records = foreach ($p in $Paths) {
      $item = Get-Item -LiteralPath $p
      [pscustomobject]@{ Path=$p; Bytes=$item.Length; WriteTime=$item.LastWriteTimeUtc.Ticks; SHA256=(Get-FileHash -LiteralPath $p).Hash }
    }
    $records | ConvertTo-Json | Set-Content "$Name.snapshot.json"
  }
  function Add-Junction([string]$Name, [string]$Target) {
    try {
      $entry = New-Item -ItemType Junction -Path $Name -Target (Resolve-Path -LiteralPath $Target).Path
      if ($entry.LinkType -ne 'Junction' -or -not ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected link type $($entry.LinkType)"
      }
      $entry | Select-Object FullName,LinkType,Target,Attributes | ConvertTo-Json -Compress | Add-Content 'links.jsonl'
    } catch {
      Write-Host "SETUP FAILED $Name : $($_.Exception.Message)"
      throw
    }
  }
  $inputs = @('real/a.png','real/b.png','real/sub/c.png','outside/d.png')
  [void][IO.Directory]::CreateDirectory((Join-Path $work 'real/sub'))
  [void][IO.Directory]::CreateDirectory((Join-Path $work 'outside'))
  for ($i=0; $i -lt $inputs.Count; $i++) {
    Invoke-Pixel "sample$i" @('sample','-o',$inputs[$i],'--width',"$((80+$i*20))",'--height','96')
  }
  Save-Snapshot 'sources-before' $inputs
  Add-Junction 'album' 'real'
  Add-Junction 'real/redirect' 'outside'
  $ids = @('a.png','b.png','sub/c.png')
  foreach ($src in @('real','album')) {
    Invoke-Pixel "$src-flat" @('audit','-i',$src,'--json')
    Invoke-Pixel "$src-deep" @('audit','-i',$src,'--json','--recursive')
    $flat = Get-Content -Raw "$src-flat.stdout" | ConvertFrom-Json
    $deep = Get-Content -Raw "$src-deep.stdout" | ConvertFrom-Json
    Assert-Ids @($flat.items.id) @('a.png','b.png')
    Assert-Ids @($deep.items.id -replace '\\','/') $ids
    Invoke-Pixel "$src-sheet" @('contact-sheet','-i',$src,'-o',"$src.png")
    if ((Get-Content -Raw "$src-sheet.stdout") -notmatch '2 tiles') { throw 'Wrong sheet count' }
    Invoke-Pixel "$src-batch" @('batch','-i',$src,'-o',"out-$src",'--recursive','--json','--brightness','0.1','--contact-sheet',"$src-batch.png",'--audit-report',"$src-report.json")
    $batch = Get-Content -Raw "$src-batch.stdout" | ConvertFrom-Json
    if ($batch.succeeded -ne 3 -or $batch.contact_sheet_tiles -ne 3) { throw 'Wrong batch count' }
    Assert-Ids @($batch.items.input -replace '\\','/') @($ids | ForEach-Object { "$src/$_" })
  }
  foreach ($suffix in @('flat.stdout','deep.stdout','batch.png','report.json')) {
    Assert-Same "real-$suffix" "album-$suffix"
  }
  Assert-Same 'real.png' 'album.png'
  foreach ($id in $ids) { Assert-Same "out-real/$id" "out-album/$id" }
  $old = @($ids | ForEach-Object { "out-real/$_" }) + @('real-batch.png','real-report.json')
  Save-Snapshot 'old-before' $old
  $base = @('batch','-i','album','-o','out-real','--recursive','--json','--brightness','0.1')
  Invoke-Pixel 'resume' $base
  $resume = Get-Content -Raw 'resume.stdout' | ConvertFrom-Json
  if ($resume.skipped -ne 3 -or $resume.succeeded -ne 0) { throw 'Ordinary resume failed' }
  Invoke-Pixel 'occupied' ($base + @('--verify-existing','--audit-report','real-report.json','--contact-sheet','real-batch.png')) 1
  $errorText = Get-Content -Raw 'occupied.stderr'
  foreach ($flag in @('--contact-sheet','--audit-report','--verify-existing')) {
    if (-not $errorText.Contains($flag)) { throw "Missing retry hint $flag" }
  }
  Invoke-Pixel 'verified' ($base + @('--verify-existing','--audit-report','retry.json','--contact-sheet','retry.png'))
  $verified = Get-Content -Raw 'verified.stdout' | ConvertFrom-Json
  if ($verified.verified_existing -ne 3 -or $verified.succeeded -ne 0) { throw 'Strict resume failed' }
  Assert-Same 'real-report.json' 'retry.json'
  Assert-Same 'real-batch.png' 'retry.png'
  Save-Snapshot 'old-after' $old
  Save-Snapshot 'sources-after' $inputs
  Assert-Same 'old-before.snapshot.json' 'old-after.snapshot.json'
  Assert-Same 'sources-before.snapshot.json' 'sources-after.snapshot.json'
  Write-Host 'PASS'
} finally {
  Pop-Location
}
