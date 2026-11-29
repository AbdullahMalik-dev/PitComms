// Embeds Windows version info so the exe identifies itself properly.
// Unsigned binaries with no metadata are far more likely to be flagged by antivirus.
fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set("ProductName", "Pitcomms");
        res.set("FileDescription", "Open source AI race engineer for F1 25 and F1 26 telemetry");
        res.set("CompanyName", "Pitcomms open source project");
        res.set("LegalCopyright", "MIT License");
        res.set("OriginalFilename", "pitcomms.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed version info: {e}");
        }
    }
}
