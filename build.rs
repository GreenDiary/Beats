fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/beats.ico");
        res.set("ProductName", "Beats");
        res.set("FileDescription", "Beats — Pure-Black AMOLED Music Player");
        res.set("CompanyName", "GreenDiary");
        res.set("LegalCopyright", "Copyright (c) GreenDiary");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource compile failed: {e}");
        }
    }
}
