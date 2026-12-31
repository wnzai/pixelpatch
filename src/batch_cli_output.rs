use std::fmt;
use std::io::{self, Write};

use pixelpatch::audit::AuditSeverity;
use pixelpatch::batch::{BatchDelivery, VerificationStatus};
use pixelpatch::outputs::{display_message, display_path, display_text};

use super::{BatchArgs, failure_line};

pub(super) type DiagnosticOutput = BatchStream<io::Stderr>;

pub(super) struct BatchOutput {
    pub(super) stdout: BatchStream<io::Stdout>,
    pub(super) stderr: DiagnosticOutput,
}

impl Default for BatchOutput {
    fn default() -> Self {
        Self {
            stdout: BatchStream::new(io::stdout()),
            stderr: BatchStream::new(io::stderr()),
        }
    }
}

impl BatchOutput {
    pub(super) fn finish_stdout(
        &mut self,
        result: anyhow::Result<()>,
        describe_publication: impl FnOnce(&mut DiagnosticOutput) -> String,
    ) -> anyhow::Result<()> {
        match self.stdout.finish() {
            Ok(()) => result,
            Err(error) => {
                let publication = describe_publication(&mut self.stderr);
                let message = format!("writing batch output: {error}. {publication}");
                match result {
                    Ok(()) => Err(anyhow::anyhow!(message)),
                    Err(cause) => Err(cause.context(message)),
                }
            }
        }
    }
}

/// Remember a stream's first error while the command completes its work and
/// continues reporting on the other stream. Never feed terminal I/O errors
/// into a publication decision.
pub(super) struct BatchStream<W> {
    writer: W,
    error: Option<io::Error>,
    attempted: bool,
}

impl<W: Write> BatchStream<W> {
    fn new(writer: W) -> Self {
        Self {
            writer,
            error: None,
            attempted: false,
        }
    }

    pub(super) fn line(&mut self, args: fmt::Arguments<'_>) {
        self.write(|writer| writeln!(writer, "{args}"));
    }

    pub(super) fn write(&mut self, write: impl FnOnce(&mut W) -> io::Result<()>) {
        self.attempted = true;
        if self.error.is_none() {
            self.error = write(&mut self.writer).err();
        }
    }

    pub(super) fn finish(&mut self) -> io::Result<()> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        if self.attempted {
            self.writer.flush()?;
        }
        Ok(())
    }
}

pub(super) fn describe_publication_failure(
    stderr: &mut DiagnosticOutput,
    args: &BatchArgs,
    delivery: &BatchDelivery,
) -> String {
    let summary = &delivery.summary;
    if args.json
        && let Some((item, error)) = summary.items.iter().find_map(|item| {
            item.error
                .as_deref()
                .filter(|_| item.verification_status != Some(VerificationStatus::RolledBack))
                .map(|error| (item, error))
        })
    {
        stderr.line(format_args!(
            "  First processing or verification error: {}",
            failure_line(item, error)
        ));
    }
    // These reasons ordinarily appear only on stdout. Keep one example per
    // category when the audit could not be delivered to the reader.
    if let Some(audit) = &summary.audit {
        let mut examples = [None; 4];
        for (item, result) in audit.items.iter().zip(&summary.items) {
            for finding in &item.findings {
                let category = match (finding.code.as_str(), finding.severity) {
                    ("processing_failed", _) if result.skipped => 0,
                    ("processing_failed", _) => continue,
                    ("source_comparison_failed", _) => 1,
                    (_, AuditSeverity::Fail) if result.error.is_none() => 2,
                    (_, AuditSeverity::Warn) => 3,
                    _ => continue,
                };
                examples[category].get_or_insert((item, finding));
            }
        }
        for (item, finding) in examples.into_iter().flatten() {
            stderr.line(format_args!(
                "  Audit [{}] {}: {}",
                finding.code,
                display_text(&item.id),
                display_message(&finding.message, &[&item.id, &item.filename])
            ));
        }
    }
    if let Some(abort) = summary.verification_abort {
        return format!(
            "Strict verification rolled back {} staged image(s) after {} direct error(s); no outputs published. Keep --verify-existing when retrying",
            abort.rolled_back, abort.errors
        );
    }
    if let Some(withheld) = delivery.withheld_by_gate {
        return format!(
            "The quality gate withheld {withheld} image(s) and any requested attachments; no outputs published"
        );
    }
    let report = args.audit.audit_report.as_deref();
    let sheet = summary.contact_sheet.as_deref();
    let written = summary.succeeded;
    if let Some(path) = report {
        stderr.line(format_args!(
            "  Published audit report: {}",
            display_path(path)
        ));
    }
    if let Some(path) = sheet {
        stderr.line(format_args!(
            "  Published contact sheet: {}",
            display_text(path)
        ));
    }
    let publication = match (written, report.is_some() || sheet.is_some()) {
        (0, true) => "Only attachments were published; no new images written".into(),
        (0, false) => "No new images or attachments were published".into(),
        (_, attachments) => format!(
            "{written} image(s) written in {}; {}",
            display_path(&args.output_dir),
            if attachments {
                "attachments published"
            } else {
                "no attachments published"
            }
        ),
    };
    let failures = summary.failed;
    let skipped = summary.skipped;
    let kept = if args.verify_existing {
        "verified"
    } else {
        "kept"
    };
    let mut message = format!(
        "{publication}. {failures} processing failure(s); {skipped} existing image(s) {kept}."
    );
    if written > 0 || report.is_some() || sheet.is_some() {
        message.push_str(" Inspect the published files before retrying. Preserve them by using fresh destinations");
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ShortWriter {
        bytes: Vec<u8>,
        fail_write: bool,
    }

    impl Write for ShortWriter {
        fn write(&mut self, input: &[u8]) -> io::Result<usize> {
            if self.fail_write {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let count = input.len().min(2);
            self.bytes.extend_from_slice(&input[..count]);
            Ok(count)
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }

    #[test]
    fn output_completes_short_writes_and_checks_flush() {
        let mut stream = BatchStream::new(ShortWriter {
            bytes: Vec::new(),
            fail_write: false,
        });
        stream.line(format_args!("a line"));
        assert_eq!(stream.writer.bytes, b"a line\n");
        assert_eq!(
            stream.finish().unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn output_keeps_the_original_write_failure() {
        let mut stream = BatchStream::new(ShortWriter {
            bytes: Vec::new(),
            fail_write: true,
        });
        stream.line(format_args!("a line"));
        stream.write(|_| panic!("a failed stream must skip subsequent writes"));
        assert_eq!(
            stream.finish().unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
    }
}
