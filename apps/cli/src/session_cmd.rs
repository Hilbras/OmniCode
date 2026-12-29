//! Session subcommand dispatch extracted from `main.rs` to keep files small.

use std::path::Path;

use omnicode_sdk::{MAIN_AGENT, SessionStore};

use crate::cli_args::SessionCmd;
use crate::{print_json, session_archive, session_compact, session_search};

pub fn run(
    home: &Path,
    cwd_hint: &Path,
    store: &SessionStore,
    cmd: &SessionCmd,
) -> Result<(), String> {
    match cmd {
        SessionCmd::Create { title } => {
            let meta = store.create(title).map_err(|e| e.to_string())?;
            print_json(&meta)
        }
        SessionCmd::List => {
            for m in store.list().map_err(|e| e.to_string())? {
                println!("{}\t{}\t{}", m.id, m.updated_at, m.title);
            }
            Ok(())
        }
        SessionCmd::Show { id } => {
            let meta = store.open_session(id).map_err(|e| e.to_string())?;
            let state = store
                .replay(id, MAIN_AGENT, None)
                .map_err(|e| e.to_string())?;
            print_json(&meta)?;
            println!(
                "events={} turn={} pending_approvals={}",
                state.events,
                state.turn,
                state.pending_approvals.len()
            );
            Ok(())
        }
        SessionCmd::Replay { id, upto } => {
            let state = store
                .replay(id, MAIN_AGENT, *upto)
                .map_err(|e| e.to_string())?;
            print_json(&state)
        }
        SessionCmd::Search {
            query,
            limit,
            offset,
            session,
            project,
            kind,
            since,
            until,
        } => session_search::run(
            store,
            session_search::SearchArgs {
                query: query.clone(),
                limit: *limit,
                offset: *offset,
                session: session.clone(),
                project: project.clone(),
                kind: kind.clone(),
                since: since.clone(),
                until: until.clone(),
            },
        ),
        SessionCmd::Rename { id, title } => {
            print_json(&store.rename(id, title).map_err(|e| e.to_string())?)
        }
        SessionCmd::Fork { id, at } => print_json(&store.fork(id, *at).map_err(|e| e.to_string())?),
        SessionCmd::Undo { id } => {
            let seq = store.undo(id).map_err(|e| e.to_string())?;
            println!("undo marker at seq {seq}");
            Ok(())
        }
        SessionCmd::Export { id } => print_json(&store.export(id).map_err(|e| e.to_string())?),
        SessionCmd::Import { file } => {
            let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
            let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            print_json(&store.import(&doc).map_err(|e| e.to_string())?)
        }
        SessionCmd::ExportZip {
            id,
            output,
            include_blobs,
            no_include_global_log,
            encrypt,
        } => session_archive::export_zip(
            store,
            id,
            output.as_deref(),
            *include_blobs,
            !*no_include_global_log,
            *encrypt,
        ),
        SessionCmd::ExportDebug {
            id,
            output,
            no_include_global_log,
        } => session_archive::export_debug(store, id, output.as_deref(), !*no_include_global_log),
        SessionCmd::ImportZip { file, force } => session_archive::import_zip(store, file, *force),
        SessionCmd::TransferExport {
            id,
            output,
            sanitize,
        } => session_archive::transfer_export(store, id, output.as_deref(), *sanitize),
        SessionCmd::TransferImport {
            file,
            target,
            apply,
            force,
        } => session_archive::transfer_import(store, file, target.as_deref(), *apply, *force),
        SessionCmd::Revert {
            id,
            turn,
            no_files,
            force,
        } => session_archive::revert(home, cwd_hint, id, *turn, !*no_files, *force),
        SessionCmd::RebuildIndex => {
            let n = store.rebuild_index().map_err(|e| e.to_string())?;
            println!("indexed {n} events");
            Ok(())
        }
        SessionCmd::Compact { id, args } => {
            session_compact::run(home, cwd_hint.to_path_buf(), id, args)
        }
    }
}
