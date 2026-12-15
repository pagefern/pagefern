//! Printing through the operating system's print system.
//!
//! Linux and macOS hand the file to CUPS with `lp`, which takes a printer,
//! copies and a page range. Windows hands it to the program registered to
//! print PDFs, which prints all pages; copies are sent as repeated jobs.

use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq)]
pub struct PrintJob {
    /// `None` uses the default printer.
    pub printer: Option<String>,
    pub copies: u32,
    /// Normalised page ranges such as "1-3,7"; `None` prints all pages.
    pub pages: Option<String>,
    pub fit_to_page: bool,
}

impl Default for PrintJob {
    fn default() -> Self {
        Self { printer: None, copies: 1, pages: None, fit_to_page: true }
    }
}

/// True where this build can send a page range to the printer.
pub const SUPPORTS_PAGE_RANGES: bool = cfg!(unix);

/// The program and arguments that print `file` on this system.
pub fn command_for(file: &Path, job: &PrintJob) -> (String, Vec<String>) {
    if cfg!(windows) {
        windows_command(file, job)
    } else {
        lp_command(file, job)
    }
}

/// `lp` arguments (CUPS, Linux and macOS).
pub fn lp_command(file: &Path, job: &PrintJob) -> (String, Vec<String>) {
    let mut args = Vec::new();
    if let Some(p) = job.printer.as_ref().filter(|p| !p.is_empty()) {
        args.push("-d".into());
        args.push(p.clone());
    }
    args.push("-n".into());
    args.push(job.copies.max(1).to_string());
    if let Some(r) = job.pages.as_ref().filter(|r| !r.is_empty()) {
        args.push("-o".into());
        args.push(format!("page-ranges={r}"));
    }
    if job.fit_to_page {
        args.push("-o".into());
        args.push("fit-to-page".into());
    }
    args.push("--".into());
    args.push(file.to_string_lossy().into_owned());
    ("lp".into(), args)
}

/// PowerShell arguments that ask the registered PDF program to print.
pub fn windows_command(file: &Path, job: &PrintJob) -> (String, Vec<String>) {
    // Single quotes in PowerShell strings are escaped by doubling them.
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let script = match job.printer.as_ref().filter(|p| !p.is_empty()) {
        Some(p) => format!(
            "Start-Process -FilePath {} -Verb PrintTo -ArgumentList {} -WindowStyle Hidden",
            quote(&file.to_string_lossy()),
            quote(&format!("\"{p}\""))
        ),
        None => format!("Start-Process -FilePath {} -Verb Print -WindowStyle Hidden", quote(&file.to_string_lossy())),
    };
    (
        "powershell".into(),
        vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script],
    )
}

/// Printers the system knows about. Empty when none are found or the
/// system has no `lpstat` (the default printer is still used).
pub fn printers() -> Vec<String> {
    if !cfg!(unix) {
        return Vec::new();
    }
    match Command::new("lpstat").arg("-e").output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Sends the job. Returns a short message for the status bar.
pub fn print(file: &Path, job: &PrintJob) -> Result<String, String> {
    let (prog, args) = command_for(file, job);
    let runs = if cfg!(windows) { job.copies.max(1) } else { 1 };
    for _ in 0..runs {
        let out = Command::new(&prog)
            .args(&args)
            .output()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound && cfg!(unix) {
                    "Printing needs CUPS (the lp command), which is not installed.".to_string()
                } else {
                    format!("Could not start {prog}: {e}")
                }
            })?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(if err.is_empty() { format!("{prog} failed") } else { err });
        }
    }
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(format!("Sent {name} to {}", job.printer.as_deref().unwrap_or("the default printer")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lp_arguments() {
        let job = PrintJob { printer: Some("Office".into()), copies: 2, pages: Some("1-3,7".into()), fit_to_page: true };
        let (prog, args) = lp_command(Path::new("/tmp/a b.pdf"), &job);
        assert_eq!(prog, "lp");
        assert_eq!(
            args,
            ["-d", "Office", "-n", "2", "-o", "page-ranges=1-3,7", "-o", "fit-to-page", "--", "/tmp/a b.pdf"]
        );
        let (_, args) = lp_command(Path::new("/x.pdf"), &PrintJob { fit_to_page: false, copies: 0, ..Default::default() });
        assert_eq!(args, ["-n", "1", "--", "/x.pdf"]);
    }

    #[test]
    fn windows_arguments_quote_the_path() {
        let (prog, args) = windows_command(Path::new("C:\\Bob's files\\a.pdf"), &PrintJob::default());
        assert_eq!(prog, "powershell");
        assert_eq!(args[3], "Start-Process -FilePath 'C:\\Bob''s files\\a.pdf' -Verb Print -WindowStyle Hidden");
        let job = PrintJob { printer: Some("HP 1".into()), ..Default::default() };
        let (_, args) = windows_command(Path::new("C:\\a.pdf"), &job);
        assert!(args[3].contains("-Verb PrintTo -ArgumentList '\"HP 1\"'"));
    }
}
