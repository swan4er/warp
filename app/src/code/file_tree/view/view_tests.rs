use std::sync::Arc;

use repo_metadata::entry::{DirectoryEntry, Entry, FileMetadata};
use repo_metadata::file_tree_store::FileTreeState;
use repo_metadata::local_model::IndexedRepoState;
use repo_metadata::repositories::DetectedRepositories;
use repo_metadata::watcher::DirectoryWatcher;
use repo_metadata::RepoMetadataModel;
use virtual_fs::{Stub, VirtualFS};
use warp_core::ui::appearance::Appearance;
use warpui::{platform::WindowStyle, App, ModelHandle};

use crate::auth::AuthStateProvider;
use crate::server::server_api::{team::MockTeamClient, workspace::MockWorkspaceClient};
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::test_util::settings::initialize_settings_for_tests;
use crate::vim_registers::VimRegisters;
use crate::workspace::sync_inputs::SyncedInputState;
use crate::workspace::ToastStack;
use crate::workspaces::user_workspaces::UserWorkspaces;

use super::{
    dot_section_label, has_markdown_descendant, path_ends_with_md, FileTreeFilterMode,
    FileTreeItem, FileTreeView, RootDirectory,
};

fn std_path(path: &std::path::Path) -> warp_util::standardized_path::StandardizedPath {
    warp_util::standardized_path::StandardizedPath::try_from_local(path).unwrap()
}

fn initialize_app(
    app: &mut App,
) -> (
    ModelHandle<DetectedRepositories>,
    ModelHandle<RepoMetadataModel>,
) {
    initialize_settings_for_tests(app);

    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| ToastStack);
    app.add_singleton_model(|_| SyncedInputState::mock());
    app.add_singleton_model(|_| VimRegisters::new());
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());

    let team_client = Arc::new(MockTeamClient::new());
    let workspace_client = Arc::new(MockWorkspaceClient::new());
    app.add_singleton_model(|ctx| {
        UserWorkspaces::mock(team_client.clone(), workspace_client.clone(), vec![], ctx)
    });

    let detected_repositories = app.add_singleton_model(|_| DetectedRepositories::default());
    let repository_metadata_model = app.add_singleton_model(RepoMetadataModel::new);
    app.add_singleton_model(|_| crate::code::opened_files::OpenedFilesModel::new());

    (detected_repositories, repository_metadata_model)
}

fn build_repo_state(repo_root: &std::path::Path) -> FileTreeState {
    let source_file = Entry::File(FileMetadata::new(
        repo_root.join("packages/app/src/main.rs"),
        false,
    ));
    let src_dir = Entry::Directory(DirectoryEntry {
        path: warp_util::standardized_path::StandardizedPath::try_from_local(
            &repo_root.join("packages/app/src"),
        )
        .unwrap(),
        children: vec![source_file],
        ignored: false,
        loaded: true,
    });
    let app_dir = Entry::Directory(DirectoryEntry {
        path: warp_util::standardized_path::StandardizedPath::try_from_local(
            &repo_root.join("packages/app"),
        )
        .unwrap(),
        children: vec![src_dir],
        ignored: false,
        loaded: true,
    });
    let packages_dir = Entry::Directory(DirectoryEntry {
        path: warp_util::standardized_path::StandardizedPath::try_from_local(
            &repo_root.join("packages"),
        )
        .unwrap(),
        children: vec![app_dir],
        ignored: false,
        loaded: true,
    });
    let root = Entry::Directory(DirectoryEntry {
        path: std_path(repo_root),
        children: vec![packages_dir],
        ignored: false,
        loaded: true,
    });
    FileTreeState::new(root, vec![], None)
}

fn build_repo_state_with_unloaded_directory(repo_root: &std::path::Path) -> FileTreeState {
    let unloaded_src_dir = Entry::Directory(DirectoryEntry {
        path: warp_util::standardized_path::StandardizedPath::try_from_local(
            &repo_root.join("src"),
        )
        .unwrap(),
        children: vec![],
        ignored: false,
        loaded: false,
    });
    let root = Entry::Directory(DirectoryEntry {
        path: std_path(repo_root),
        children: vec![unloaded_src_dir],
        ignored: false,
        loaded: true,
    });
    FileTreeState::new(root, vec![], None)
}

#[test]
fn repo_transition_unregisters_lazy_loaded_path() {
    VirtualFS::test("file_tree_repo_transition", |dirs, mut vfs| {
        vfs.mkdir("repo/.git/objects")
            .mkdir("repo/packages/app/src")
            .with_files(vec![
                Stub::FileWithContent("repo/.git/HEAD", "ref: refs/heads/main"),
                Stub::FileWithContent("repo/.git/config", "[core]\n\trepositoryformatversion = 0"),
                Stub::FileWithContent("repo/packages/app/src/main.rs", "fn main() {}\n"),
            ]);

        let repo_root = dirs.tests().join("repo");
        let displayed_root = repo_root.join("packages/app");
        let canonical_repo_root =
            warp_util::standardized_path::StandardizedPath::from_local_canonicalized(&repo_root)
                .unwrap();

        App::test((), |mut app| async move {
            let (detected_repositories, repository_metadata_model) = initialize_app(&mut app);

            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            detected_repositories.update(&mut app, |repositories, _ctx| {
                repositories.insert_test_repo_root(canonical_repo_root.clone());
            });

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![displayed_root.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view.registered_lazy_loaded_paths.contains(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(
                        &displayed_root
                    )
                    .unwrap()
                ));
                let displayed_std =
                    warp_util::standardized_path::StandardizedPath::try_from_local(&displayed_root)
                        .unwrap();
                assert_eq!(
                    view.root_directories
                        .get(&displayed_std)
                        .map(|root_dir| root_dir.entry.root_directory().to_local_path_lossy()),
                    Some(displayed_root.clone())
                );
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(model.is_lazy_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(
                        &displayed_root
                    )
                    .unwrap(),
                    ctx
                ));
            });

            repository_metadata_model.update(&mut app, |model, ctx| {
                model.insert_test_state(canonical_repo_root, build_repo_state(&repo_root), ctx);
            });

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_root_directories(vec![displayed_root.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                let displayed_std =
                    warp_util::standardized_path::StandardizedPath::try_from_local(&displayed_root)
                        .unwrap();
                let repo_std =
                    warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap();
                assert!(!view.registered_lazy_loaded_paths.contains(&displayed_std));
                assert_eq!(view.root_for_path(&displayed_std), Some(repo_std.clone()));
                assert_eq!(
                    view.root_directories
                        .get(&displayed_std)
                        .map(|root_dir| (**root_dir.entry.root_directory()).clone()),
                    Some(repo_std)
                );
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(!model.is_lazy_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(
                        &displayed_root
                    )
                    .unwrap(),
                    ctx
                ));
            });
        });
    });
}

#[test]
fn repo_backed_unloaded_directory_loads_through_model() {
    VirtualFS::test("file_tree_repo_backed_load", |dirs, mut vfs| {
        vfs.mkdir("repo/.git/objects")
            .mkdir("repo/src/nested")
            .with_files(vec![
                Stub::FileWithContent("repo/.git/HEAD", "ref: refs/heads/main"),
                Stub::FileWithContent(
                    "repo/.git/config",
                    "[core]
\trepositoryformatversion = 0",
                ),
                Stub::FileWithContent(
                    "repo/src/nested/main.rs",
                    "fn main() {}
",
                ),
            ]);

        let repo_root = dirs.tests().join("repo");
        let src_dir = repo_root.join("src");
        let nested_dir = repo_root.join("src/nested");
        let source_file = repo_root.join("src/nested/main.rs");
        let canonical_repo_root =
            warp_util::standardized_path::StandardizedPath::from_local_canonicalized(&repo_root)
                .unwrap();

        App::test((), |mut app| async move {
            let (detected_repositories, repository_metadata_model) = initialize_app(&mut app);

            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            detected_repositories.update(&mut app, |repositories, _ctx| {
                repositories.insert_test_repo_root(canonical_repo_root.clone());
            });
            repository_metadata_model.update(&mut app, |model, ctx| {
                model.insert_test_state(
                    canonical_repo_root,
                    build_repo_state_with_unloaded_directory(&repo_root),
                    ctx,
                );
            });

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![repo_root.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(!view
                    .root_directories
                    .get(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                            .unwrap()
                    )
                    .is_some_and(|root_dir| root_dir.entry.contains(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(
                            &source_file
                        )
                        .unwrap()
                    )));
            });

            file_tree_view.update(&mut app, |view, ctx| {
                view.ensure_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&src_dir)
                        .unwrap(),
                    ctx,
                );
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view
                    .root_directories
                    .get(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                            .unwrap()
                    )
                    .is_some_and(|root_dir| root_dir.entry.contains(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(
                            &nested_dir
                        )
                        .unwrap()
                    )));
            });

            file_tree_view.update(&mut app, |view, ctx| {
                view.ensure_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&nested_dir)
                        .unwrap(),
                    ctx,
                );
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view
                    .root_directories
                    .get(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                            .unwrap()
                    )
                    .is_some_and(|root_dir| root_dir.entry.contains(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(
                            &source_file
                        )
                        .unwrap()
                    )));
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(!model.is_lazy_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                    ctx
                ));
                let id = repo_metadata::RepositoryIdentifier::local(
                    warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                );
                assert!(model.get_repository(&id, ctx).is_some_and(|state| {
                    state.entry.contains(
                        &warp_util::standardized_path::StandardizedPath::try_from_local(
                            &source_file,
                        )
                        .unwrap(),
                    )
                }));
            });
        });
    });
}

#[test]
fn pending_repository_root_does_not_register_lazy_loaded_path() {
    VirtualFS::test("file_tree_pending_repo_root", |dirs, mut vfs| {
        vfs.mkdir("repo/.git/objects").with_files(vec![
            Stub::FileWithContent("repo/.git/HEAD", "ref: refs/heads/main"),
            Stub::FileWithContent("repo/.git/config", "[core]\n\trepositoryformatversion = 0"),
        ]);

        let repo_root = dirs.tests().join("repo");
        let canonical_repo_root =
            warp_util::standardized_path::StandardizedPath::from_local_canonicalized(&repo_root)
                .unwrap();

        App::test((), |mut app| async move {
            let (detected_repositories, repository_metadata_model) = initialize_app(&mut app);
            let directory_watcher = app.add_singleton_model(DirectoryWatcher::new);

            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);
            let repository_handle = directory_watcher.update(&mut app, |watcher, ctx| {
                watcher
                    .add_directory(canonical_repo_root.clone(), ctx)
                    .unwrap()
            });

            detected_repositories.update(&mut app, |repositories, _ctx| {
                repositories.insert_test_repo_root(canonical_repo_root.clone());
            });
            repository_metadata_model.update(&mut app, |model, ctx| {
                model.index_directory(repository_handle, ctx).unwrap();
            });
            repository_metadata_model.read(&app, |model, ctx| {
                let id = repo_metadata::RepositoryIdentifier::local(
                    warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                );
                assert!(matches!(
                    model.repository_state(&id, ctx),
                    Some(IndexedRepoState::Pending)
                ));
            });

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![repo_root.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(!view.registered_lazy_loaded_paths.contains(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap()
                ));
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(!model.is_lazy_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                    ctx
                ));
                let id = repo_metadata::RepositoryIdentifier::local(
                    warp_util::standardized_path::StandardizedPath::try_from_local(&repo_root)
                        .unwrap(),
                );
                assert!(matches!(
                    model.repository_state(&id, ctx),
                    Some(IndexedRepoState::Pending)
                ));
            });
        });
    });
}

#[test]
fn failed_lazy_loaded_path_registration_is_retried() {
    VirtualFS::test("file_tree_lazy_loaded_path_retry", |dirs, mut vfs| {
        let displayed_root = dirs.tests().join("late_dir");

        App::test((), |mut app| async move {
            let (_detected_repositories, repository_metadata_model) = initialize_app(&mut app);

            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![displayed_root.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(!view.registered_lazy_loaded_paths.contains(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(
                        &displayed_root
                    )
                    .unwrap()
                ));
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(!model.is_lazy_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(
                        &displayed_root
                    )
                    .unwrap(),
                    ctx
                ));
            });

            vfs.mkdir("late_dir")
                .with_files(vec![Stub::FileWithContent("late_dir/file.txt", "content")]);

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_root_directories(vec![displayed_root.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view.registered_lazy_loaded_paths.contains(&std_path(&displayed_root)));
                assert!(matches!(
                    view.root_directories.get(&std_path(&displayed_root)).map(|root_dir| &root_dir.entry),
                    Some(entry)
                        if entry.contains(&std_path(&displayed_root.join("file.txt")))
                ));
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(model.is_lazy_loaded_path(
                    &warp_util::standardized_path::StandardizedPath::try_from_local(
                        &displayed_root
                    )
                    .unwrap(),
                    ctx
                ));
            });
        });
    });
}

// ── Ancestor grouping (APP-4106) ────────────────────────────────────

#[test]
fn sibling_roots_are_preserved() {
    VirtualFS::test("file_tree_sibling_roots", |dirs, mut vfs| {
        vfs.mkdir("tree/a").mkdir("tree/b").with_files(vec![
            Stub::FileWithContent("tree/a/x.txt", "x"),
            Stub::FileWithContent("tree/b/y.txt", "y"),
        ]);
        let a = dirs.tests().join("tree/a");
        let b = dirs.tests().join("tree/b");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![a.clone(), b.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert_eq!(view.displayed_directories, vec![std_path(&a), std_path(&b)]);
            });
        });
    });
}

#[test]
fn auto_expand_overrides_selection_when_most_recent_root_changes() {
    VirtualFS::test(
        "file_tree_auto_expand_overrides_on_new_root",
        |dirs, mut vfs| {
            vfs.mkdir("code/foo").mkdir("other").with_files(vec![
                Stub::FileWithContent("code/foo/file.txt", "x"),
                Stub::FileWithContent("other/file.txt", "y"),
            ]);
            let code = dirs.tests().join("code");
            let other = dirs.tests().join("other");

            App::test((), |mut app| async move {
                let _ = initialize_app(&mut app);
                let (_, file_tree_view) =
                    app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

                // Start with `code` as the only root and select its header.
                file_tree_view.update(&mut app, |view, ctx| {
                    view.set_is_active(true, ctx);
                    view.set_root_directories(vec![code.clone()], ctx);
                    view.auto_expand_to_most_recent_directory(ctx);
                });
                file_tree_view.read(&app, |view, _ctx| {
                    let selected = view.selected_item.as_ref().unwrap();
                    assert_eq!(selected.root, std_path(&code));
                });

                // Now cd to a brand-new root. `other` becomes most-recent.
                // Selection must move to `other`, not stay on `code`.
                file_tree_view.update(&mut app, |view, ctx| {
                    view.set_root_directories(vec![other.clone(), code.clone()], ctx);
                    view.auto_expand_to_most_recent_directory(ctx);
                });

                file_tree_view.read(&app, |view, _ctx| {
                    let selected = view.selected_item.as_ref().expect("selection set");
                    assert_eq!(selected.root, std_path(&other));
                });
            });
        },
    );
}

#[test]
fn auto_expand_preserves_existing_selection() {
    VirtualFS::test(
        "file_tree_auto_expand_preserves_selection",
        |dirs, mut vfs| {
            vfs.mkdir("tree/sub")
                .with_files(vec![Stub::FileWithContent("tree/sub/file.txt", "content")]);
            let tree = dirs.tests().join("tree");
            let sub = tree.join("sub");

            App::test((), |mut app| async move {
                let _ = initialize_app(&mut app);
                let (_, file_tree_view) =
                    app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

                file_tree_view.update(&mut app, |view, ctx| {
                    view.set_is_active(true, ctx);
                    view.set_root_directories(vec![tree.clone()], ctx);
                });

                // Simulate a prior explicit selection (e.g. user focused a
                // file in the code editor and `scroll_to_file` selected it).
                file_tree_view.update(&mut app, |view, ctx| {
                    view.toggle_folder_expansion(&std_path(&tree), &std_path(&sub), ctx);
                    let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                    let (index, _) = root_dir
                        .items
                        .iter()
                        .enumerate()
                        .find(|(_, item)| item.path() == &std_path(&sub))
                        .expect("sub directory is flattened");
                    let id = super::FileTreeIdentifier {
                        root: std_path(&tree),
                        index,
                    };
                    view.select_id(&id, ctx);
                });

                // Auto-expand must not override that selection with the root header.
                file_tree_view.update(&mut app, |view, ctx| {
                    view.auto_expand_to_most_recent_directory(ctx);
                });

                file_tree_view.read(&app, |view, _ctx| {
                    let selected = view.selected_item.clone().expect("selection set");
                    let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                    let selected_path = root_dir.items.get(selected.index).unwrap().path();
                    assert_eq!(selected_path, &std_path(&sub));
                });
            });
        },
    );
}

#[test]
fn click_on_file_under_absorbed_descendant_keeps_file_selected() {
    // Simulates: user clicks a file in the tree. The code view opens it,
    // which causes `DirectoriesChanged` to fire with the file's
    // parent/repo added. The resulting `set_root_directories` must NOT
    // override the user's file selection with the cwd-follow parent.
    VirtualFS::test(
        "file_tree_click_file_preserves_selection",
        |dirs, mut vfs| {
            vfs.mkdir("code/warp-server")
                .with_files(vec![Stub::FileWithContent(
                    "code/warp-server/main.rs",
                    "fn main() {}\n",
                )]);
            let code = dirs.tests().join("code");
            let warp_server = code.join("warp-server");
            let main_rs = warp_server.join("main.rs");

            App::test((), |mut app| async move {
                let _ = initialize_app(&mut app);
                let (_, file_tree_view) =
                    app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

                // Seed with `code` as the only root and expand warp-server so
                // main.rs is materialized in the flattened items.
                file_tree_view.update(&mut app, |view, ctx| {
                    view.set_is_active(true, ctx);
                    view.set_root_directories(vec![code.clone()], ctx);
                    view.toggle_folder_expansion(&std_path(&code), &std_path(&warp_server), ctx);
                });

                // Simulate a click on main.rs (select_id is what the click
                // action and the active-file scroll both go through).
                file_tree_view.update(&mut app, |view, ctx| {
                    let root_dir = view.root_directories.get(&std_path(&code)).unwrap();
                    let (index, _) = root_dir
                        .items
                        .iter()
                        .enumerate()
                        .find(|(_, item)| item.path() == &std_path(&main_rs))
                        .expect("main.rs materialized");
                    let id = super::FileTreeIdentifier {
                        root: std_path(&code),
                        index,
                    };
                    view.select_id(&id, ctx);
                });

                // Now `DirectoriesChanged` fires as a side effect of the file
                // opening in a code view — the working-directories-model adds
                // the file's repo/parent (warp-server) to the active set.
                file_tree_view.update(&mut app, |view, ctx| {
                    view.set_root_directories(vec![warp_server.clone(), code.clone()], ctx);
                });

                file_tree_view.read(&app, |view, _ctx| {
                    // Selection is still on main.rs, not on warp-server.
                    let selected = view.selected_item.clone().expect("selection");
                    let root_dir = view.root_directories.get(&std_path(&code)).unwrap();
                    let path = root_dir.items.get(selected.index).unwrap().path();
                    assert_eq!(path, &std_path(&main_rs));
                    // And we didn't set a pending focus target that could
                    // later steal focus back to the parent directory.
                    assert!(view.pending_focus_target.is_none());
                });
            });
        },
    );
}

#[test]
fn pending_focus_target_does_not_re_scroll_after_first_apply() {
    // After the initial focus-follow scrolls to the cwd, subsequent
    // rebuilds (e.g. from repo-metadata updates) must keep the
    // selection but NOT re-scroll, so user scrolling is respected.
    VirtualFS::test("file_tree_pending_respects_user_scroll", |dirs, mut vfs| {
        vfs.mkdir("tree/warp-server")
            .with_files(vec![Stub::FileWithContent(
                "tree/warp-server/main.rs",
                "fn main() {}\n",
            )]);
        let tree = dirs.tests().join("tree");
        let warp_server = tree.join("warp-server");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![warp_server.clone(), tree.clone()], ctx);
            });

            // Initial apply should have scrolled once.
            file_tree_view.read(&app, |view, _ctx| {
                let pending = view.pending_focus_target.as_ref().expect("pending");
                assert!(pending.scrolled);
            });

            // Simulate a later rebuild (e.g. metadata update). Selection
            // should still land on warp-server, but `scrolled` must stay
            // true (no re-scroll).
            file_tree_view.update(&mut app, |view, _ctx| {
                view.rebuild_flattened_items();
                view.apply_pending_focus_target();
            });

            file_tree_view.read(&app, |view, _ctx| {
                let selected = view.selected_item.clone().expect("selection");
                let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                let path = root_dir.items.get(selected.index).unwrap().path();
                assert_eq!(path, &std_path(&warp_server));
                let pending = view.pending_focus_target.as_ref().expect("pending");
                assert!(pending.scrolled, "scrolled flag stays set after re-apply");
            });
        });
    });
}

#[test]
fn focus_follows_absorbed_descendant_once_its_item_is_materialized() {
    VirtualFS::test("file_tree_focus_follow_deferred", |dirs, mut vfs| {
        vfs.mkdir("tree/warp-server")
            .with_files(vec![Stub::FileWithContent(
                "tree/warp-server/main.rs",
                "fn main() {}\n",
            )]);
        let tree = dirs.tests().join("tree");
        let warp_server = tree.join("warp-server");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // User cd's into warp-server with ~/tree as the ancestor root.
            // The warp-server entry should be materialized by indexing and
            // selected as the focus-follow target.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![warp_server.clone(), tree.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                // Single displayed root, descendant absorbed.
                assert_eq!(view.displayed_directories, vec![std_path(&tree)]);
                // Selection landed on warp-server's directory header.
                let selected = view.selected_item.clone().expect("selection set");
                assert_eq!(selected.root, std_path(&tree));
                let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                let selected_item = root_dir
                    .items
                    .get(selected.index)
                    .expect("selected index in range");
                assert_eq!(selected_item.path(), &std_path(&warp_server));
                // Pending target is preserved across rebuilds so later
                // repo-metadata updates don't override the cwd-follow
                // selection. It clears when the user interacts explicitly
                // (see pending_focus_target_cleared_on_user_select).
                let pending = view
                    .pending_focus_target
                    .as_ref()
                    .expect("pending target preserved");
                assert_eq!(pending.root, std_path(&tree));
                assert_eq!(pending.path, std_path(&warp_server));
                // The initial apply scrolled; later applies must not
                // re-scroll so user scrolling is respected.
                assert!(pending.scrolled, "initial apply scrolls the tree");
            });

            // User clicks somewhere else (simulated via select_id). Pending
            // target must clear so future rebuilds don't re-steal focus.
            file_tree_view.update(&mut app, |view, ctx| {
                let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                let id = super::FileTreeIdentifier {
                    root: std_path(&tree),
                    index: 0,
                };
                // Sanity: the first item is the root header, not warp-server.
                assert_ne!(
                    root_dir.items.first().unwrap().path(),
                    &std_path(&warp_server)
                );
                view.select_id(&id, ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view.pending_focus_target.is_none());
            });
        });
    });
}

#[test]
fn descendant_is_absorbed_into_ancestor() {
    VirtualFS::test("file_tree_absorb_descendant", |dirs, mut vfs| {
        vfs.mkdir("tree/a")
            .with_files(vec![Stub::FileWithContent("tree/a/x.txt", "x")]);
        let tree = dirs.tests().join("tree");
        let a = tree.join("a");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                // Input in most-recent-first order: descendant first.
                view.set_root_directories(vec![a.clone(), tree.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                // Only the ancestor survives as a displayed root.
                assert_eq!(view.displayed_directories, vec![std_path(&tree)]);
                assert!(view.root_directories.contains_key(&std_path(&tree)));
                assert!(!view.root_directories.contains_key(&std_path(&a)));
                // The absorbed descendant is expanded inside the surviving root.
                let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                assert!(root_dir.expanded_folders.contains(&std_path(&a)));
            });
        });
    });
}

#[test]
fn cd_into_descendant_absorbs_into_existing_ancestor_root() {
    VirtualFS::test("file_tree_cd_into_descendant", |dirs, mut vfs| {
        vfs.mkdir("tree/a/z")
            .with_files(vec![Stub::FileWithContent("tree/a/z/file.txt", "f")]);
        let tree = dirs.tests().join("tree");
        let z = tree.join("a/z");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // Start with only the ancestor displayed.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![tree.clone()], ctx);
            });

            // Simulate cd-ing into ~/tree/a/z by emitting the descendant as the
            // most-recent path.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_root_directories(vec![z.clone(), tree.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                // Still a single root, no new top-level entry.
                assert_eq!(view.displayed_directories, vec![std_path(&tree)]);
                // Ancestor chain is auto-expanded down to the cwd.
                let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                assert!(root_dir
                    .expanded_folders
                    .contains(&std_path(&tree.join("a"))));
                assert!(root_dir.expanded_folders.contains(&std_path(&z)));
            });
        });
    });
}

#[test]
fn explicit_collapse_blocks_auto_expand_on_absorption() {
    VirtualFS::test("file_tree_collapse_blocks_expand", |dirs, mut vfs| {
        vfs.mkdir("tree/a/z")
            .with_files(vec![Stub::FileWithContent("tree/a/z/file.txt", "f")]);
        let tree = dirs.tests().join("tree");
        let a = tree.join("a");
        let z = a.join("z");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // Start with the ancestor displayed and explicitly collapse `a`.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![tree.clone()], ctx);
                // First expand so the toggle records a collapse.
                view.toggle_folder_expansion(&std_path(&tree), &std_path(&a), ctx);
                view.toggle_folder_expansion(&std_path(&tree), &std_path(&a), ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view.is_explicitly_collapsed(&std_path(&tree), &std_path(&a)));
            });

            // Now cd into ~/tree/a/z. Auto-expansion must not re-open `a`.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_root_directories(vec![z.clone(), tree.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                let root_dir = view.root_directories.get(&std_path(&tree)).unwrap();
                assert!(!root_dir.expanded_folders.contains(&std_path(&a)));
                assert!(!root_dir.expanded_folders.contains(&std_path(&z)));
                assert!(view.is_explicitly_collapsed(&std_path(&tree), &std_path(&a)));
            });
        });
    });
}

#[test]
fn absorption_migrates_expanded_and_explicitly_collapsed_state() {
    VirtualFS::test("file_tree_absorb_migrates_state", |dirs, mut vfs| {
        vfs.mkdir("tree/a/z")
            .with_files(vec![Stub::FileWithContent("tree/a/z/file.txt", "f")]);
        let tree = dirs.tests().join("tree");
        let a = tree.join("a");
        let z = a.join("z");

        App::test((), |mut app| async move {
            let _ = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // Start with `a` as a standalone top-level root and record
            // an explicit collapse on `a/z` under that standalone root.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![a.clone()], ctx);
                // Expand then collapse z so the toggle records a collapse on it.
                view.toggle_folder_expansion(&std_path(&a), &std_path(&z), ctx);
                view.toggle_folder_expansion(&std_path(&a), &std_path(&z), ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view.is_explicitly_collapsed(&std_path(&a), &std_path(&z)));
            });

            // Now absorb `a` into `tree` by adding the ancestor.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_root_directories(vec![a.clone(), tree.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                // Standalone absorbed-root entry is gone.
                assert!(!view.root_directories.contains_key(&std_path(&a)));
                // Its explicit-collapse state moved over to the ancestor.
                assert!(view.is_explicitly_collapsed(&std_path(&tree), &std_path(&z)));
            });
        });
    });
}

#[test]
fn absorbed_descendant_is_unregistered_from_lazy_loaded_paths() {
    VirtualFS::test("file_tree_absorb_unregisters_lazy", |dirs, mut vfs| {
        vfs.mkdir("tree/a")
            .with_files(vec![Stub::FileWithContent("tree/a/x.txt", "x")]);
        let tree = dirs.tests().join("tree");
        let a = tree.join("a");

        App::test((), |mut app| async move {
            let (_, repository_metadata_model) = initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // Initial state: `a` alone is a standalone lazy-loaded root.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_is_active(true, ctx);
                view.set_root_directories(vec![a.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(view.registered_lazy_loaded_paths.contains(&std_path(&a)));
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(model.is_lazy_loaded_path(&std_path(&a), ctx));
            });

            // Add the ancestor. `a` should be absorbed and its lazy-loaded
            // registration should be cleaned up.
            file_tree_view.update(&mut app, |view, ctx| {
                view.set_root_directories(vec![a.clone(), tree.clone()], ctx);
            });

            file_tree_view.read(&app, |view, _ctx| {
                assert!(!view.registered_lazy_loaded_paths.contains(&std_path(&a)));
                assert!(view.registered_lazy_loaded_paths.contains(&std_path(&tree)));
            });
            repository_metadata_model.read(&app, |model, ctx| {
                assert!(!model.is_lazy_loaded_path(&std_path(&a), ctx));
            });
        });
    });
}

// ---------------------------------------------------------------------------
// Markdown filter — pure helpers
// ---------------------------------------------------------------------------

#[test]
fn path_ends_with_md_recognises_only_md_extension() {
    assert!(path_ends_with_md("readme.md"));
    assert!(path_ends_with_md("a/b/c.md"));
    assert!(path_ends_with_md("FOO.MD"));
    assert!(path_ends_with_md("Notes.Md"));
    // Anything that doesn't end with `.md` must not match.
    assert!(!path_ends_with_md("readme.markdown"));
    assert!(!path_ends_with_md(".md.txt"));
    assert!(!path_ends_with_md("md"));
    assert!(!path_ends_with_md(""));
    assert!(!path_ends_with_md("readme.rs"));
}

#[test]
fn dot_section_label_strips_dot_and_uppercases() {
    assert_eq!(dot_section_label(".cursor"), Some("CURSOR".to_string()));
    assert_eq!(dot_section_label(".claude"), Some("CLAUDE".to_string()));
    assert_eq!(dot_section_label(".worktree"), Some("WORKTREE".to_string()));
    // Mixed case in the directory name still uppercases.
    assert_eq!(dot_section_label(".MyConfig"), Some("MYCONFIG".to_string()));
    // Non-dot names and bare dot-paths are not section labels.
    assert_eq!(dot_section_label("src"), None);
    assert_eq!(dot_section_label("."), None);
    assert_eq!(dot_section_label(".."), None);
    assert_eq!(dot_section_label(""), None);
}

// Helper: build a `FileTreeEntry` synthetically from `(path, is_directory)`
// pairs, where each non-root path's parent must already be present in the
// list. Children are added in input order. Avoids any filesystem I/O.
fn build_entry_tree(
    root: &std::path::Path,
    nodes: &[(&std::path::Path, bool)],
) -> repo_metadata::FileTreeEntry {
    use repo_metadata::entry::{DirectoryEntry, Entry, FileMetadata};

    fn build_dir(path: &std::path::Path, all: &[(&std::path::Path, bool)]) -> DirectoryEntry {
        let mut children = Vec::new();
        for (p, is_dir) in all.iter() {
            if p.parent() != Some(path) {
                continue;
            }
            if *is_dir {
                children.push(Entry::Directory(build_dir(p, all)));
            } else {
                children.push(Entry::File(FileMetadata::new(p.to_path_buf(), false)));
            }
        }
        DirectoryEntry {
            path: warp_util::standardized_path::StandardizedPath::try_from_local(path).unwrap(),
            children,
            ignored: false,
            loaded: true,
        }
    }

    Entry::Directory(build_dir(root, nodes)).into()
}

// ---------------------------------------------------------------------------
// has_markdown_descendant
// ---------------------------------------------------------------------------

#[test]
fn has_markdown_descendant_is_true_when_md_anywhere_in_subtree() {
    let repo = std::path::PathBuf::from("/repo_md_yes");
    let docs = repo.join("docs");
    let readme = docs.join("readme.md");
    let entry = build_entry_tree(&repo, &[(docs.as_path(), true), (readme.as_path(), false)]);

    assert!(has_markdown_descendant(&entry, &std_path(&repo)));
    assert!(has_markdown_descendant(&entry, &std_path(&docs)));
}

#[test]
fn has_markdown_descendant_is_false_when_no_md_files() {
    let repo = std::path::PathBuf::from("/repo_md_no");
    let src = repo.join("src");
    let main = src.join("main.rs");
    let entry = build_entry_tree(&repo, &[(src.as_path(), true), (main.as_path(), false)]);

    assert!(!has_markdown_descendant(&entry, &std_path(&repo)));
    assert!(!has_markdown_descendant(&entry, &std_path(&src)));
}

#[test]
fn has_markdown_descendant_short_circuits_on_deep_md() {
    // A `.md` deep under several non-md siblings should still flip the
    // outer ancestors to true.
    let repo = std::path::PathBuf::from("/repo_md_deep");
    let a = repo.join("a");
    let b = a.join("b");
    let c = b.join("c");
    let note = c.join("note.md");
    let other = a.join("other.rs");
    let entry = build_entry_tree(
        &repo,
        &[
            (a.as_path(), true),
            (other.as_path(), false),
            (b.as_path(), true),
            (c.as_path(), true),
            (note.as_path(), false),
        ],
    );

    assert!(has_markdown_descendant(&entry, &std_path(&repo)));
    assert!(has_markdown_descendant(&entry, &std_path(&a)));
    assert!(has_markdown_descendant(&entry, &std_path(&b)));
    assert!(has_markdown_descendant(&entry, &std_path(&c)));
}

// ---------------------------------------------------------------------------
// flatten_markdown_entry_for_root
// ---------------------------------------------------------------------------

// Helper: install a synthetic root directory into `view`, switch to
// OnlyMarkdown mode, run a rebuild, and return the items for the caller to
// inspect. Mirrors what `set_root_directories` + `set_filter_mode` would do
// but without any RepoMetadataModel / VirtualFS plumbing — the tree is fully
// in-memory.
fn install_root_and_flatten(
    view: &mut FileTreeView,
    root: warp_util::standardized_path::StandardizedPath,
    entry: repo_metadata::FileTreeEntry,
) {
    use std::collections::{HashMap, HashSet};

    let mut expanded_folders = HashSet::new();
    expanded_folders.insert(root.clone());
    view.root_directories.insert(
        root.clone(),
        RootDirectory {
            entry,
            expanded_folders,
            items: Vec::new(),
            item_states: HashMap::new(),
            remote_host_id: None,
        },
    );
    view.displayed_directories = vec![root];
    view.filter_mode = FileTreeFilterMode::OnlyMarkdown;
    view.rebuild_flattened_items();
}

fn item_label(item: &FileTreeItem) -> String {
    match item {
        FileTreeItem::File {
            metadata, depth, ..
        } => {
            format!("file:{}@{}", metadata.path.as_str(), depth)
        }
        FileTreeItem::DirectoryHeader {
            directory, depth, ..
        } => {
            format!("dir:{}@{}", directory.path.as_str(), depth)
        }
        FileTreeItem::SectionLabel { label } => format!("label:{label}"),
    }
}

#[test]
fn flatten_markdown_keeps_only_md_files_under_non_dot_root() {
    VirtualFS::test("flatten_md_only", |_dirs, _vfs| {
        App::test((), |mut app| async move {
            initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            let repo = std::path::PathBuf::from("/repo_only_md");
            let docs = repo.join("docs");
            let readme = docs.join("readme.md");
            let main = docs.join("main.rs");
            let bin = repo.join("bin.exe");
            let entry = build_entry_tree(
                &repo,
                &[
                    (docs.as_path(), true),
                    (readme.as_path(), false),
                    (main.as_path(), false),
                    (bin.as_path(), false),
                ],
            );

            file_tree_view.update(&mut app, |view, _ctx| {
                install_root_and_flatten(view, std_path(&repo), entry);
            });

            file_tree_view.read(&app, |view, _ctx| {
                let items = &view.root_directories[&std_path(&repo)].items;
                let labels: Vec<String> = items.iter().map(item_label).collect();

                // Non-md files at the root are dropped.
                assert!(
                    !labels.iter().any(|l| l.contains("bin.exe")),
                    "bin.exe should be filtered out: {labels:?}"
                );
                // The docs directory is a non-dot nested dir → DirectoryHeader (collapsed by default).
                assert!(
                    labels
                        .iter()
                        .any(|l| l.starts_with("dir:") && l.contains("/docs@")),
                    "docs/ should appear as DirectoryHeader: {labels:?}"
                );
                // No SectionLabel for the workspace root or for non-dot dirs.
                assert!(
                    !labels.iter().any(|l| l.starts_with("label:")),
                    "non-dot tree must not produce section labels: {labels:?}"
                );
            });
        })
    });
}

#[test]
fn flatten_markdown_skips_directories_without_md_descendants() {
    VirtualFS::test("flatten_md_skip_empty", |_dirs, _vfs| {
        App::test((), |mut app| async move {
            initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            let repo = std::path::PathBuf::from("/repo_skip_empty");
            let docs = repo.join("docs");
            let readme = docs.join("readme.md");
            let no_md_dir = repo.join("vendor");
            let no_md_file = no_md_dir.join("lib.rs");
            let entry = build_entry_tree(
                &repo,
                &[
                    (docs.as_path(), true),
                    (readme.as_path(), false),
                    (no_md_dir.as_path(), true),
                    (no_md_file.as_path(), false),
                ],
            );

            file_tree_view.update(&mut app, |view, _ctx| {
                install_root_and_flatten(view, std_path(&repo), entry);
            });

            file_tree_view.read(&app, |view, _ctx| {
                let items = &view.root_directories[&std_path(&repo)].items;
                let labels: Vec<String> = items.iter().map(item_label).collect();

                assert!(
                    labels.iter().any(|l| l.contains("/docs@")),
                    "docs/ should remain because it contains a .md: {labels:?}"
                );
                assert!(
                    !labels.iter().any(|l| l.contains("/vendor")),
                    "vendor/ has no .md descendants and must be hidden: {labels:?}"
                );
            });
        })
    });
}

#[test]
fn flatten_markdown_renders_nested_dot_dirs_as_directory_headers() {
    VirtualFS::test("flatten_md_nested_dot", |_dirs, _vfs| {
        App::test((), |mut app| async move {
            initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // Non-dot workspace root with `src/.git` (depth > 0) containing a .md.
            // Only depth-0 dot-dirs earn SectionLabel; deeper ones stay DirectoryHeader.
            let repo = std::path::PathBuf::from("/repo_nested_dot");
            let src = repo.join("src");
            let nested_dot = src.join(".git");
            let nested_md = nested_dot.join("hooks_readme.md");
            let entry = build_entry_tree(
                &repo,
                &[
                    (src.as_path(), true),
                    (nested_dot.as_path(), true),
                    (nested_md.as_path(), false),
                ],
            );

            file_tree_view.update(&mut app, |view, _ctx| {
                // Pre-expand src so its children are visible.
                let mut expanded = std::collections::HashSet::new();
                expanded.insert(std_path(&repo));
                expanded.insert(std_path(&src));
                view.root_directories.insert(
                    std_path(&repo),
                    crate::code::file_tree::view::RootDirectory {
                        entry,
                        expanded_folders: expanded,
                        items: Vec::new(),
                        item_states: std::collections::HashMap::new(),
                        remote_host_id: None,
                    },
                );
                view.displayed_directories = vec![std_path(&repo)];
                view.filter_mode =
                    crate::code::file_tree::view::FileTreeFilterMode::OnlyMarkdown;
                view.rebuild_flattened_items();
            });

            file_tree_view.read(&app, |view, _ctx| {
                let items = &view.root_directories[&std_path(&repo)].items;
                let labels: Vec<String> = items.iter().map(item_label).collect();

                // `src` is a non-dot dir at depth 0 → DirectoryHeader.
                assert!(
                    labels
                        .iter()
                        .any(|l| l.starts_with("dir:") && l.contains("/src@0")),
                    "src/ should be a DirectoryHeader at depth 0: {labels:?}"
                );
                // `.git` is nested at depth > 0 → DirectoryHeader, not SectionLabel.
                assert!(
                    labels
                        .iter()
                        .any(|l| l.starts_with("dir:") && l.contains("/.git@")),
                    "nested .git should be a DirectoryHeader: {labels:?}"
                );
                assert!(
                    !labels.iter().any(|l| l.starts_with("label:")),
                    "no section labels for deeply nested dot-dirs: {labels:?}"
                );
            });
        })
    });
}

#[test]
fn flatten_markdown_dot_displayed_root_emits_section_label() {
    VirtualFS::test("flatten_md_dot_root", |_dirs, _vfs| {
        App::test((), |mut app| async move {
            initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // The workspace root itself starts with a dot.
            let dot_root = std::path::PathBuf::from("/.cursor");
            let prompt = dot_root.join("prompt.md");
            let entry = build_entry_tree(&dot_root, &[(prompt.as_path(), false)]);

            file_tree_view.update(&mut app, |view, _ctx| {
                install_root_and_flatten(view, std_path(&dot_root), entry);
            });

            file_tree_view.read(&app, |view, _ctx| {
                let items = &view.root_directories[&std_path(&dot_root)].items;
                let labels: Vec<String> = items.iter().map(item_label).collect();

                assert_eq!(
                    labels.first().map(String::as_str),
                    Some("label:CURSOR"),
                    "first item must be the CURSOR section label: {labels:?}"
                );
                assert!(
                    labels.iter().any(|l| l.contains("prompt.md@1")),
                    "prompt.md must be indented one level under the label: {labels:?}"
                );
            });
        })
    });
}

#[test]
fn flatten_markdown_top_level_dot_dir_under_non_dot_root_emits_section_label() {
    VirtualFS::test("flatten_md_top_level_dot", |_dirs, _vfs| {
        App::test((), |mut app| async move {
            initialize_app(&mut app);
            let (_, file_tree_view) = app.add_window(WindowStyle::NotStealFocus, FileTreeView::new);

            // Non-dot workspace root `/my-project` containing `.claude/` at the
            // top level. `.claude` must be promoted to SectionLabel("CLAUDE") and
            // its children rendered at depth 1.
            let repo = std::path::PathBuf::from("/my-project");
            let claude_dir = repo.join(".claude");
            let note = claude_dir.join("note.md");
            let src = repo.join("src");
            let main_rs = src.join("main.rs");
            let entry = build_entry_tree(
                &repo,
                &[
                    (claude_dir.as_path(), true),
                    (note.as_path(), false),
                    (src.as_path(), true),
                    (main_rs.as_path(), false),
                ],
            );

            file_tree_view.update(&mut app, |view, _ctx| {
                install_root_and_flatten(view, std_path(&repo), entry);
            });

            file_tree_view.read(&app, |view, _ctx| {
                let items = &view.root_directories[&std_path(&repo)].items;
                let labels: Vec<String> = items.iter().map(item_label).collect();

                // `.claude` at depth 0 → SectionLabel.
                assert!(
                    labels.iter().any(|l| l == "label:CLAUDE"),
                    ".claude/ must appear as SectionLabel CLAUDE: {labels:?}"
                );
                // Its child note.md is indented at depth 1.
                assert!(
                    labels.iter().any(|l| l.contains("note.md@1")),
                    "note.md must be indented at depth 1 under CLAUDE: {labels:?}"
                );
                // Non-dot `src` has no .md descendants and must be hidden.
                assert!(
                    !labels.iter().any(|l| l.contains("/src")),
                    "src/ has no .md descendants and must be absent: {labels:?}"
                );
                // No DirectoryHeader for `.claude` itself.
                assert!(
                    !labels.iter().any(|l| l.starts_with("dir:") && l.contains("/.claude")),
                    ".claude must not appear as DirectoryHeader: {labels:?}"
                );
            });
        })
    });
}
