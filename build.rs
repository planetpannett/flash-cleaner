//! Builds the app icon, version details and a Windows manifest into the program files
//! (flash-cleaner.exe and flash-cleaner-setup.exe), so Windows shows the icon in Explorer, on the
//! taskbar and on the Start menu shortcut. Proper version details and a manifest also make the
//! programs look like normal, well-behaved apps to antivirus checks.
fn main() {
    println!("cargo:rerun-if-changed=assets/flash_cleaner.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/flash_cleaner.ico");
        res.set("ProductName", "Flash Cleaner");
        res.set("FileDescription", "Flash Cleaner");
        res.set("CompanyName", "Anthony Pannett");
        res.set("LegalCopyright", "Copyright (c) 2026 Anthony Pannett");
        res.set("Comments", "Cleans junk, updates drivers and apps, and looks after your drives.");
        // Runs as administrator, like CCleaner: Windows asks once when it opens, and every tool
        // (Storage Spaces, restore points, drivers, wipes, repairs) then works with no more
        // prompts. Setup needs administrator rights to install anyway.
        res.set_manifest(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="FlashCleaner" version="1.0.0.0" processorArchitecture="amd64"/>
  <description>Flash Cleaner</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#,
        );
        if let Err(e) = res.compile() {
            // Don't fail the build over the icon; the window still sets its icon at run time.
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
