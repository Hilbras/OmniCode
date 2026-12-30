#!/usr/bin/env python3
"""Tiny fake LSP server for omnicode-lsp / Lsp tool tests (JSON-RPC over stdio)."""
import json
import os
import sys
import time

LOG_PATH = os.environ.get("FAKE_LSP_LOG")


def log(event, **fields):
    if not LOG_PATH:
        return
    entry = {"event": event}
    entry.update(fields)
    try:
        with open(LOG_PATH, "a", encoding="utf-8") as handle:
            handle.write(json.dumps(entry) + "\n")
    except OSError:
        pass


def read_message():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        if line in (b"\r\n", b"\n"):
            break
        name, _, value = line.decode("utf-8", "replace").partition(":")
        headers[name.strip().lower()] = value.strip()
    length = int(headers.get("content-length", "0"))
    if length <= 0:
        return None
    data = sys.stdin.buffer.read(length)
    return json.loads(data.decode("utf-8"))


def write_message(message):
    body = json.dumps(message, separators=(",", ":")).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
    sys.stdout.buffer.flush()


def result(msg_id, value):
    write_message({"jsonrpc": "2.0", "id": msg_id, "result": value})


def error(msg_id, code, message):
    write_message({"jsonrpc": "2.0", "id": msg_id, "error": {"code": code, "message": message}})


def notify(method, params):
    write_message({"jsonrpc": "2.0", "method": method, "params": params})


def diagnostics_for(uri, text):
    items = []
    for index, line in enumerate(text.splitlines()):
        if "ERROR" in line:
            items.append({
                "range": {"start": {"line": index, "character": 0}, "end": {"line": index, "character": 5}},
                "severity": 1, "source": "fake", "code": "E1", "message": "fake error",
            })
        if "TODO" in line:
            items.append({
                "range": {"start": {"line": index, "character": 0}, "end": {"line": index, "character": 4}},
                "severity": 2, "source": "fake", "code": "W1", "message": "fake todo",
            })
    notify("textDocument/publishDiagnostics", {"uri": uri, "diagnostics": items})
    log("diagnostics", count=len(items))


def main():
    docs = {}
    root_uri = ""
    initialized = False
    while True:
        message = read_message()
        if message is None:
            break
        method = message.get("method")
        msg_id = message.get("id")
        params = message.get("params") or {}
        if method is None and msg_id == 900:
            log("config_response", result=message.get("result"))
            continue
        if method == "initialize":
            root_uri = params.get("rootUri", "")
            log(
                "initialize",
                root_uri=root_uri,
                init_options=params.get("initializationOptions"),
                client=params.get("clientInfo", {}).get("name"),
            )
            result(msg_id, {
                "capabilities": {
                    "textDocumentSync": 1,
                    "hoverProvider": True,
                    "definitionProvider": True,
                    "referencesProvider": True,
                    "documentSymbolProvider": True,
                    "workspaceSymbolProvider": True,
                },
                "serverInfo": {"name": "fake-lsp", "version": "0.1"},
            })
        elif method == "initialized":
            initialized = True
            log("initialized")
            # Ask the client for workspace configuration (exercises server->client requests).
            write_message({
                "jsonrpc": "2.0", "id": 900, "method": "workspace/configuration",
                "params": {"items": [{"section": "a"}, {"section": "b"}]},
            })
        elif method == "textDocument/didOpen":
            doc = params.get("textDocument") or {}
            uri = doc.get("uri", "")
            docs[uri] = {"version": doc.get("version", 1), "text": doc.get("text", ""), "languageId": doc.get("languageId", "")}
            log("didOpen", uri=uri, language_id=docs[uri]["languageId"], version=docs[uri]["version"])
            diagnostics_for(uri, docs[uri]["text"])
        elif method == "textDocument/didChange":
            doc = params.get("textDocument") or {}
            uri = doc.get("uri", "")
            changes = params.get("contentChanges") or []
            text = changes[0].get("text", "") if changes else ""
            state = docs.setdefault(uri, {"version": 0, "text": "", "languageId": ""})
            state["version"] = doc.get("version", state["version"] + 1)
            state["text"] = text
            log("didChange", uri=uri, version=state["version"])
            diagnostics_for(uri, text)
        elif method == "textDocument/hover":
            doc_id = (params.get("textDocument") or {}).get("uri", "")
            pos = params.get("position") or {}
            line = pos.get("line", 0)
            char = pos.get("character", 0)
            log("hover", uri=doc_id, line=line, character=char)
            if line == 99:
                result(msg_id, None)
            else:
                state = docs.get(doc_id, {"version": 0, "languageId": ""})
                value = f"hover {state.get('languageId','')} v{state.get('version',0)} at {line}:{char}"
                result(msg_id, {
                    "contents": {"kind": "markdown", "value": value},
                    "range": {"start": {"line": line, "character": char}, "end": {"line": line, "character": char + 1}},
                })
        elif method == "textDocument/definition":
            doc_id = (params.get("textDocument") or {}).get("uri", "")
            pos = params.get("position") or {}
            line = pos.get("line", 0)
            char = pos.get("character", 0)
            log("definition", uri=doc_id, line=line, character=char)
            if line == 98:
                result(msg_id, [])
            else:
                result(msg_id, [{
                    "targetUri": doc_id,
                    "targetRange": {"start": {"line": 4, "character": 0}, "end": {"line": 4, "character": 1}},
                    "targetSelectionRange": {"start": {"line": 2, "character": 3}, "end": {"line": 2, "character": 5}},
                    "originSelectionRange": {"start": {"line": line, "character": char}, "end": {"line": line, "character": char + 1}},
                }])
        elif method == "textDocument/references":
            doc_id = (params.get("textDocument") or {}).get("uri", "")
            pos = params.get("position") or {}
            log("references", uri=doc_id, line=pos.get("line", 0), character=pos.get("character", 0),
                include_declaration=(params.get("context") or {}).get("includeDeclaration"))
            other = doc_id.replace("lib.rs", "other.rs") if doc_id.endswith("lib.rs") else doc_id
            result(msg_id, [
                {"uri": doc_id, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}},
                {"uri": other, "range": {"start": {"line": 6, "character": 2}, "end": {"line": 6, "character": 4}}},
            ])
        elif method == "textDocument/documentSymbol":
            log("documentSymbol", uri=(params.get("textDocument") or {}).get("uri", ""))
            result(msg_id, [{
                "name": "Widget", "kind": 23, "detail": "struct",
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 5, "character": 0}},
                "selectionRange": {"start": {"line": 1, "character": 6}, "end": {"line": 1, "character": 12}},
                "children": [{
                    "name": "run", "kind": 12,
                    "range": {"start": {"line": 2, "character": 2}, "end": {"line": 4, "character": 1}},
                    "selectionRange": {"start": {"line": 2, "character": 6}, "end": {"line": 2, "character": 9}},
                }],
            }])
        elif method == "workspace/symbol":
            query = params.get("query", "")
            log("workspaceSymbol", query=query)
            if query == "none":
                result(msg_id, [])
            elif query == "__slow__":
                time.sleep(0.8)
                result(msg_id, [])
            else:
                base = root_uri.rstrip("/")
                result(msg_id, [{
                    "name": query or "main", "kind": 12, "containerName": "app",
                    "location": {"uri": f"{base}/src/main.rs", "range": {"start": {"line": 4, "character": 0}, "end": {"line": 4, "character": 4}}},
                }])
        elif method == "shutdown":
            log("shutdown")
            result(msg_id, None)
        elif method == "exit":
            log("exit")
            break
        elif method == "$/cancelRequest":
            log("cancel", id=params.get("id"))
        elif msg_id is not None:
            if initialized:
                error(msg_id, -32601, f"method not found: {method}")
            else:
                error(msg_id, -32002, "not initialized")
        else:
            log("notification", method=method)


if __name__ == "__main__":
    main()
