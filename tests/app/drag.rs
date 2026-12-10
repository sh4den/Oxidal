use super::*;
use crate::config::session::SessionKind;

fn session(name: &str, folder_id: Option<Uuid>) -> Session {
    let mut session = Session::new(name, SessionKind::Ssh);
    session.folder_id = folder_id;
    session
}

fn names(sessions: &[Session]) -> Vec<&str> {
    sessions.iter().map(|s| s.name.as_str()).collect()
}

#[test]
fn dropping_before_a_row_reorders_and_adopts_its_folder() {
    let folder = Uuid::new_v4();
    let mut sessions = vec![
        session("a", None),
        session("b", None),
        session("c", Some(folder)),
    ];
    let (a, c) = (sessions[0].id, sessions[2].id);

    assert!(reorder_sessions(&mut sessions, a, DropTarget::Before(c)));
    assert_eq!(names(&sessions), vec!["b", "a", "c"]);
    assert_eq!(sessions[1].folder_id, Some(folder));
}

#[test]
fn dropping_into_a_folder_appends_and_ungrouping_clears_the_folder() {
    let folder = Uuid::new_v4();
    let mut sessions = vec![
        session("a", None),
        session("b", Some(folder)),
        session("c", Some(folder)),
    ];
    let (a, b) = (sessions[0].id, sessions[1].id);

    assert!(reorder_sessions(
        &mut sessions,
        a,
        DropTarget::Into(Some(folder))
    ));
    assert_eq!(names(&sessions), vec!["b", "c", "a"]);
    assert_eq!(sessions[2].folder_id, Some(folder));

    assert!(reorder_sessions(&mut sessions, b, DropTarget::Into(None)));
    assert_eq!(names(&sessions), vec!["c", "a", "b"]);
    assert_eq!(sessions[2].folder_id, None);
}

#[test]
fn unknown_targets_leave_the_list_untouched() {
    let mut sessions = vec![session("a", None), session("b", None)];
    let b = sessions[1].id;

    assert!(!reorder_sessions(
        &mut sessions,
        b,
        DropTarget::Before(Uuid::new_v4())
    ));
    assert_eq!(names(&sessions), vec!["a", "b"]);
    assert!(!reorder_sessions(
        &mut sessions,
        Uuid::new_v4(),
        DropTarget::Into(None)
    ));
    assert_eq!(names(&sessions), vec!["a", "b"]);
}

#[test]
fn folders_reorder_before_a_target_or_to_the_end() {
    let mut folders = vec![
        SessionFolder::new("a"),
        SessionFolder::new("b"),
        SessionFolder::new("c"),
    ];
    let (a, c) = (folders[0].id, folders[2].id);

    assert!(reorder_folders(&mut folders, c, DropTarget::Before(a)));
    assert_eq!(folder_names(&folders), ["c", "a", "b"]);
    assert!(reorder_folders(&mut folders, c, DropTarget::Into(None)));
    assert_eq!(folder_names(&folders), ["a", "b", "c"]);
    assert!(!reorder_folders(
        &mut folders,
        a,
        DropTarget::Before(Uuid::new_v4())
    ));
    assert_eq!(folder_names(&folders), ["a", "b", "c"]);
}

fn folder_names(folders: &[SessionFolder]) -> Vec<String> {
    folders.iter().map(|f| f.name.clone()).collect()
}

fn child_of(name: &str, parent: &SessionFolder) -> SessionFolder {
    let mut folder = SessionFolder::new(name);
    folder.parent_id = Some(parent.id);
    folder
}

#[test]
fn folders_nest_into_a_folder_and_adopt_the_parent_of_a_sibling() {
    let a = SessionFolder::new("a");
    let b = SessionFolder::new("b");
    let a1 = child_of("a1", &a);
    let (a_id, b_id, a1_id) = (a.id, b.id, a1.id);
    let mut folders = vec![a, b, a1];

    assert!(reorder_folders(
        &mut folders,
        b_id,
        DropTarget::Into(Some(a_id))
    ));
    let b = folders.iter().find(|f| f.id == b_id).unwrap();
    assert_eq!(b.parent_id, Some(a_id));

    assert!(reorder_folders(
        &mut folders,
        b_id,
        DropTarget::Before(a1_id)
    ));
    assert_eq!(folder_names(&folders), ["a", "b", "a1"]);
    assert_eq!(folders[1].parent_id, Some(a_id));

    assert!(reorder_folders(
        &mut folders,
        b_id,
        DropTarget::Before(a_id)
    ));
    assert_eq!(folder_names(&folders), ["b", "a", "a1"]);
    assert_eq!(folders[0].parent_id, None);
}

#[test]
fn a_folder_cannot_move_into_itself_or_its_descendants() {
    let a = SessionFolder::new("a");
    let a1 = child_of("a1", &a);
    let a11 = child_of("a11", &a1);
    let (a_id, a1_id, a11_id) = (a.id, a1.id, a11.id);
    let mut folders = vec![a, a1, a11];

    for target in [
        DropTarget::Into(Some(a_id)),
        DropTarget::Before(a_id),
        DropTarget::Into(Some(a1_id)),
        DropTarget::Into(Some(a11_id)),
        DropTarget::Before(a11_id),
    ] {
        assert!(!reorder_folders(&mut folders, a_id, target), "{target:?}");
    }
    assert_eq!(folder_names(&folders), ["a", "a1", "a11"]);
    assert_eq!(folders[0].parent_id, None);
}
