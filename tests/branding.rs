use std::process::Command;

#[test]
fn both_entry_points_identify_as_duetdiff() {
    for exe in [env!("CARGO_BIN_EXE_duetdiff"), env!("CARGO_BIN_EXE_bcr")] {
        let output = Command::new(exe).arg("--version").output().unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            concat!("DuetDiff ", env!("CARGO_PKG_VERSION"))
        );
    }
}
