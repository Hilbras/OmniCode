//! Scope keys and visibility isolation (repository A vs B, session, channel,
//! workspace; global is always visible) — spec 0022a.

use omnicode_memory::{
    MemoryDraft, MemoryError, MemoryScope, MemoryStore, Provenance, ScopeView, scope_key,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

#[test]
fn scope_keys_are_stable_and_require_ids() {
    assert_eq!(scope_key(&MemoryScope::Global).unwrap(), "global");
    assert_eq!(
        scope_key(&MemoryScope::Workspace {
            workspace_id: "ws-1".into()
        })
        .unwrap(),
        "workspace:ws-1"
    );
    assert_eq!(
        scope_key(&MemoryScope::Repository {
            repository_id: "repo-a".into()
        })
        .unwrap(),
        "repository:repo-a"
    );
    assert_eq!(
        scope_key(&MemoryScope::Session {
            session_id: "s-1".into()
        })
        .unwrap(),
        "session:s-1"
    );
    assert_eq!(
        scope_key(&MemoryScope::Channel {
            channel_id: "chan-1".into()
        })
        .unwrap(),
        "channel:chan-1"
    );
    for scope in [
        MemoryScope::Workspace {
            workspace_id: "".into(),
        },
        MemoryScope::Repository {
            repository_id: " ".into(),
        },
        MemoryScope::Session {
            session_id: "\t".into(),
        },
        MemoryScope::Channel {
            channel_id: "".into(),
        },
    ] {
        assert!(matches!(
            scope_key(&scope).unwrap_err(),
            MemoryError::InvalidScope(_)
        ));
    }
    let json = serde_json::to_value(MemoryScope::Repository {
        repository_id: "repo-a".into(),
    })
    .unwrap();
    assert_eq!(
        json,
        serde_json::json!({"kind": "repository", "repository_id": "repo-a"})
    );
}

fn create_in(store: &mut MemoryStore, content: &str, scope: MemoryScope, now: i64) -> String {
    store
        .create(MemoryDraft::new(content, scope, Provenance::User), now)
        .unwrap()
        .id
}

#[test]
fn repository_scope_isolates_repository_a_from_repository_b() {
    let (_dir, mut store) = open_store();
    let global = create_in(&mut store, "global fact", MemoryScope::Global, 1);
    let repo_a = create_in(
        &mut store,
        "repo A deploy endpoint",
        MemoryScope::Repository {
            repository_id: "repo-a".into(),
        },
        2,
    );
    let repo_b = create_in(
        &mut store,
        "repo B deploy endpoint acme-internal",
        MemoryScope::Repository {
            repository_id: "repo-b".into(),
        },
        3,
    );
    let repo_a_same_name = create_in(
        &mut store,
        "repo A api endpoint",
        MemoryScope::Repository {
            repository_id: "repo-a".into(),
        },
        4,
    );

    let view_a = ScopeView::new()
        .with_workspace("ws")
        .with_repository("repo-a")
        .with_session("session-a");
    let view_b = ScopeView::new()
        .with_workspace("ws")
        .with_repository("repo-b")
        .with_session("session-b");

    let ids_a: Vec<_> = store
        .list_visible(&view_a)
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    assert!(ids_a.contains(&global));
    assert!(ids_a.contains(&repo_a));
    assert!(ids_a.contains(&repo_a_same_name));
    assert!(!ids_a.contains(&repo_b));
    let exported_a = serde_json::to_string(&store.list_visible(&view_a).unwrap()).unwrap();
    assert!(!exported_a.contains("acme-internal"));

    let ids_b: Vec<_> = store
        .list_visible(&view_b)
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    assert!(ids_b.contains(&global));
    assert!(ids_b.contains(&repo_b));
    assert!(!ids_b.contains(&repo_a));

    // Direct id reads are scope-checked too.
    assert!(store.get_visible(&repo_b, &view_a).unwrap().is_none());
    assert!(store.get_visible(&repo_b, &view_b).unwrap().is_some());
    assert!(store.get_visible(&global, &view_a).unwrap().is_some());
    // The raw store get remains unscoped for admin/history paths.
    assert!(store.get(&repo_b).unwrap().is_some());

    // A viewer without a repository id sees only global scope.
    let bare = ScopeView::new();
    let bare_ids: Vec<_> = store
        .list_visible(&bare)
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    assert_eq!(bare_ids, vec![global]);
}

#[test]
fn session_workspace_and_channel_scopes_isolate_readers() {
    let (_dir, mut store) = open_store();
    let global = create_in(&mut store, "global", MemoryScope::Global, 1);
    let ws1 = create_in(
        &mut store,
        "workspace 1",
        MemoryScope::Workspace {
            workspace_id: "ws-1".into(),
        },
        2,
    );
    let ws2 = create_in(
        &mut store,
        "workspace 2",
        MemoryScope::Workspace {
            workspace_id: "ws-2".into(),
        },
        3,
    );
    let repo = create_in(
        &mut store,
        "repo",
        MemoryScope::Repository {
            repository_id: "repo-a".into(),
        },
        4,
    );
    let session_1 = create_in(
        &mut store,
        "session one only",
        MemoryScope::Session {
            session_id: "s-1".into(),
        },
        5,
    );
    let session_2 = create_in(
        &mut store,
        "session two only",
        MemoryScope::Session {
            session_id: "s-2".into(),
        },
        6,
    );
    let channel_1 = create_in(
        &mut store,
        "channel one only",
        MemoryScope::Channel {
            channel_id: "c-1".into(),
        },
        7,
    );
    let channel_2 = create_in(
        &mut store,
        "channel two only",
        MemoryScope::Channel {
            channel_id: "c-2".into(),
        },
        8,
    );

    let first = ScopeView::new()
        .with_workspace("ws-1")
        .with_repository("repo-a")
        .with_session("s-1")
        .with_channel("c-1");
    let second = ScopeView::new()
        .with_workspace("ws-1")
        .with_repository("repo-a")
        .with_session("s-2")
        .with_channel("c-1");
    let other_workspace = ScopeView::new()
        .with_workspace("ws-2")
        .with_repository("repo-a")
        .with_session("s-1")
        .with_channel("c-2");

    let first_ids: Vec<_> = store
        .list_visible(&first)
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    for id in [&global, &ws1, &repo, &session_1, &channel_1] {
        assert!(first_ids.contains(id), "first should see {id}");
    }
    for id in [&ws2, &session_2, &channel_2] {
        assert!(!first_ids.contains(id), "first must not see {id}");
    }

    let second_ids: Vec<_> = store
        .list_visible(&second)
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    assert!(second_ids.contains(&session_2));
    assert!(second_ids.contains(&repo));
    assert!(!second_ids.contains(&session_1));

    let other_ids: Vec<_> = store
        .list_visible(&other_workspace)
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    assert!(other_ids.contains(&ws2));
    assert!(other_ids.contains(&channel_2));
    assert!(other_ids.contains(&session_1));
    assert!(!other_ids.contains(&ws1));
    assert!(!other_ids.contains(&channel_1));
}

#[test]
fn out_of_scope_get_visible_and_forget_visibility_are_isolated() {
    let (_dir, mut store) = open_store();
    let id = create_in(
        &mut store,
        "session private note",
        MemoryScope::Session {
            session_id: "s-private".into(),
        },
        1,
    );
    let outsider = ScopeView::new().with_session("s-other");
    let insider = ScopeView::new().with_session("s-private");
    assert!(store.get_visible(&id, &outsider).unwrap().is_none());
    assert!(store.get_visible(&id, &insider).unwrap().is_some());
    // The raw get still works for administrative mutation.
    assert_eq!(
        store.get(&id).unwrap().unwrap().content,
        "session private note"
    );
}
