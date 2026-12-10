// 실행 파일에 아이콘(리소스 ID 1)과 버전 정보를 넣는다.
// 이름은 모든 언어에서 WindowSplit (작업 관리자·설정 앱에서 FileDescription이 프로그램 이름으로 보인다).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("assets/icon.ico", "1");
    res.set("ProductName", "WindowSplit");
    res.set("FileDescription", "WindowSplit");
    res.set("InternalName", "WindowSplit");
    res.set("OriginalFilename", "WindowSplit.exe");
    res.compile().expect("리소스 컴파일 실패");
}
