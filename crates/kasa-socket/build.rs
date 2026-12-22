//! Windows 에서 kasaterm-cli.exe 에 아이콘과 버전 정보를 박는다 — 없으면 탐색기·작업 관리자에 이름 없는 콘솔 프로그램으로 보인다.
//! 이 패키지의 라이브러리는 앱도 쓰니 자원은 kasaterm-cli 실행 파일에만 붙인다(compile_for).

fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../assets/app.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/app.ico")
            .set("CompanyName", "momewomo")
            .set("FileDescription", "kasaterm command line")
            .set("ProductName", "kasaterm")
            .set("InternalName", "kasaterm-cli")
            .set("OriginalFilename", "kasaterm-cli.exe")
            .set("LegalCopyright", "Copyright (c) 2026 2rami. MIT License.");
        if let Err(e) = res.compile_for("kasaterm-cli") {
            println!("cargo:warning=winresource embed failed: {e}");
        }
    }
}
