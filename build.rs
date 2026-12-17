// Embeds the program icon (and version info) into tidyframe.exe, so Explorer, the taskbar and
// shortcuts show it even without the installer.
fn main() {
    println!("cargo:rerun-if-changed=packaging/tidyframe.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/tidyframe.ico");
        res.set("ProductName", "TidyFrame");
        res.set("FileDescription", "TidyFrame photo sorter");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
