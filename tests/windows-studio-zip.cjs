// Run on Windows with Node 20+, PowerShell 7 and a built PixelPatch binary.
const assert = require("node:assert/strict");
const {execFileSync, spawn} = require("node:child_process");
const {createHash} = require("node:crypto");
const {once} = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vm = require("node:vm");

const binary = process.argv[2] || "target/debug/pixelpatch.exe";
const studio = fs.readFileSync(path.join(__dirname, "../web/batch-zip.js"), "utf8");
const batchZip = vm.runInThisContext(studio + "\nbatchZip");
const hash = bytes => createHash("sha256").update(bytes).digest("hex");

// Keep the expected names explicit and independent of Studio's sanitization.
// The source names travel in multipart fields, so even CON is safe to test.
const long = "长".repeat(48);
const fixtures = [
  ["春天", "春天"], ["春天", "春天"], ["Photo", "Photo"], ["photo", "photo"],
  ["café", "café"], ["cafe\u0301", "café"], ["Ａ", "A"], ["A", "A"],
  [long + "甲", long], [long + "乙", long], ["a:b", "a_b"], ["a?b", "a_b"],
  ["CON", "CON"], ["con", "con"], ["AUX", "AUX"], ["NUL", "NUL"],
  ["PRN", "PRN"], ["COM1", "COM1"], ["LPT9", "LPT9"], ["COM¹", "COM1"],
  ["a.b", "a_b"], ["..", "_"], ["图像 01", "图像_01"], ["测试", "测试"],
];

async function check(url, dir, images, format, ext) {
  const form = new FormData();
  form.set("format", format);
  fixtures.forEach(([stem], i) => form.append("images", images[i], stem + ".png"));
  const response = await fetch(url + "/api/batch", {method: "POST", body: form});
  assert.equal(response.status, 200);
  const batch = await response.json();
  assert.equal(batch.succeeded, fixtures.length);
  assert.equal(batch.items.length, fixtures.length);
  const expected = new Map();
  batch.items.forEach((item, i) => {
    assert.equal(item.filename, fixtures[i][0] + ".png");
    assert.equal(item.mime_type, "image/" + format);
    const number = String(i + 1).padStart(2, "0");
    const name = number + "-" + fixtures[i][1] + "-pixelpatch." + ext;
    expected.set(name, hash(Buffer.from(item.image_base64, "base64")));
  });
  assert.equal(new Set(expected.values()).size, fixtures.length);
  const archive = batchZip.create(batch.items);
  fs.writeFileSync(path.join(dir, format + ".zip"), Buffer.from(await archive.arrayBuffer()));
  const nextForm = new FormData();
  nextForm.set("format", format);
  nextForm.append("images", images[1], fixtures[0][0] + ".png");
  const nextResponse = await fetch(url + "/api/batch", {method: "POST", body: nextForm});
  assert.equal(nextResponse.status, 200);
  const next = await nextResponse.json();
  assert.equal(next.succeeded, 1);
  const continuation = batchZip.create(next.items, [0], [25]);
  fs.writeFileSync(path.join(dir, format + "-next.zip"), Buffer.from(await continuation.arrayBuffer()));
  expected.set("25-春天-pixelpatch." + ext, hash(Buffer.from(next.items[0].image_base64, "base64")));
  execFileSync("pwsh", ["-NoProfile", "-NonInteractive", "-Command",
    "$ErrorActionPreference = 'Stop'; Expand-Archive -LiteralPath " + format +
    ".zip -DestinationPath " + format + "; Expand-Archive -LiteralPath " + format +
    "-next.zip -DestinationPath " + format], {cwd: dir, stdio: "inherit"});
  const output = path.join(dir, format);
  const names = fs.readdirSync(output);
  assert.deepEqual(names.sort(), [...expected.keys()].sort());
  for (const name of names) {
    assert.equal(hash(fs.readFileSync(path.join(output, name))), expected.get(name), name);
  }
  console.log(format, names.length, "extracted files matched exact names and SHA-256");
}

async function main() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixelpatch-zip-"));
  const server = spawn(binary, ["serve", "--port", "0"], {stdio: ["ignore", "pipe", "inherit"]});
  try {
    const [data] = await once(server.stdout, "data");
    const url = data.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    const images = fixtures.map((_, i) => {
      const file = path.join(dir, i + ".png");
      execFileSync(binary, ["sample", "--width", String(i + 32), "--height", "24", "-o", file]);
      return new Blob([fs.readFileSync(file)], {type: "image/png"});
    });
    await check(url, dir, images, "png", "png");
    await check(url, dir, images, "jpeg", "jpg");
    await check(url, dir, images, "webp", "webp");
  } finally {
    server.kill();
    fs.rmSync(dir, {recursive: true, force: true});
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
