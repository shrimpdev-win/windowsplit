// 실행 파일에 아이콘(리소스 ID 1)과 버전 정보를 넣는다.
// 이름은 모든 언어에서 WindowSplit (작업 관리자·설정 앱에서 FileDescription이 프로그램 이름으로 보인다).
fn main() {
    embed_editor();
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("assets/icon.ico", "1");
    res.set("ProductName", "WindowSplit");
    res.set("FileDescription", "WindowSplit");
    res.set("InternalName", "WindowSplit");
    res.set("OriginalFilename", "WindowSplit.exe");
    // winresource pads each RC line, so omit the optional XML declaration at byte zero.
    res.set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
                        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2,PerMonitor</dpiAwareness>
    </windowsSettings>
  </application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#);
    res.compile().expect("리소스 컴파일 실패");
}

// Pack the assembled page once. Cross builds without the Windows compression
// API can still embed the same UTF-8 markup with a zero size prefix.
fn embed_editor() {
    for asset in ["editor.html", "editor.css", "i18n.js", "editor.js"] {
        println!("cargo:rerun-if-changed=ui/{asset}");
    }
    let page = include_str!("ui/editor.html")
        .replace("/*__CSS__*/", include_str!("ui/editor.css"))
        .replace(
            "/*__JS__*/",
            concat!(
                include_str!("ui/i18n.js"),
                "\n",
                include_str!("ui/editor.js")
            ),
        );
    #[cfg(windows)]
    let (size, bytes) = (
        u32::try_from(page.len()).unwrap(),
        pack(page.as_bytes()).expect("compress editor"),
    );
    #[cfg(not(windows))]
    let (size, bytes) = (0u32, page.into_bytes());
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        out.join("editor.bin"),
        [size.to_le_bytes().as_slice(), &bytes].concat(),
    )
    .expect("embed editor");
}

#[cfg(windows)]
fn pack(input: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Storage::Compression::{
        CloseCompressor, Compress, CreateCompressor, COMPRESS_ALGORITHM_MSZIP,
    };

    unsafe {
        let mut handle = null_mut();
        if CreateCompressor(COMPRESS_ALGORITHM_MSZIP, null(), &mut handle) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut size = 0;
        let src = input.as_ptr().cast();
        Compress(handle, src, input.len(), null_mut(), 0, &mut size);
        let result = if size == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            let mut buf = vec![0; size];
            if Compress(
                handle,
                src,
                input.len(),
                buf.as_mut_ptr().cast(),
                size,
                &mut size,
            ) == 0
            {
                Err(std::io::Error::last_os_error())
            } else {
                buf.truncate(size);
                Ok(buf)
            }
        };
        CloseCompressor(handle);
        result
    }
}
