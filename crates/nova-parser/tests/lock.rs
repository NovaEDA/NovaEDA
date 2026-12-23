use nova_parser::utils::fs::try_lock;

#[test]
fn only_one_holds_a_lock_at_a_time() {
    let folder = std::env::temp_dir().join(format!("nova-lock-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("demo.nva_lck");

    let first = try_lock(&path).unwrap().expect("nobody has it");
    assert!(try_lock(&path).unwrap().is_none());
    drop(first);
    // The file stays, and can be locked again.
    assert!(path.exists());
    assert!(try_lock(&path).unwrap().is_some());

    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_lock_in_a_folder_that_is_not_there_is_an_error() {
    let path = std::env::temp_dir().join("nova-no-such-folder/demo.nva_lck");
    assert!(try_lock(&path).is_err());
}
