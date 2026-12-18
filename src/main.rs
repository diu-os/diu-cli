// diu — the DIU OS userland SDK/CLI (ADR D-123 stage 2 + D-130 slice 1).
//
// Five verbs:
//   diu new <module_id>          scaffold a gene package (gene.json + README)
//   diu test [path] [--tier N]   run the kernel's Gate 1 validator LOCALLY —
//                                the exact same code the server runs on publish
//                                (diu_kernel::gate1), zero drift by construction
//   diu import [path] [--tier N] candidate-import (D-130): Gate 1 + INV-039
//                                triple. Does NOT publish, does not touch
//                                modules, does not require DIU_TOKEN.
//   diu publish [path] --project <uuid> --engine <engine.py> [--inputs <json>]
//                                draft → engine code → a server sandbox run of
//                                that exact code → publish (Q-681). The server
//                                re-runs every gate and is authoritative.
//   diu mcp                      MCP server over stdio for AI agents (D-139):
//                                four offline, read-only kernel tools
//
// Env for publish: DIU_API (default https://diu-os.com), DIU_TOKEN (JWT, required).
// `diu import` reads neither.
//
// What the local gate CANNOT check (server-only, by design):
//   - Q-96 retraction: the retracted_dois list lives on the instance;
//   - the sandbox run of the engine code (publish drives it on the server),
//     project ownership, the DOI existence advisory (Q-677).
// `diu test` / `diu import` say so explicitly instead of pretending (K-4).

mod mcp;

use diu_kernel::digest::canonical_digest;
use diu_kernel::gate1::{validate_gate1, Gate1Failure, ValidateGate1Options};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_API: &str = "https://diu-os.com";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("new") => cmd_new(&args[1..]),
        Some("test") => cmd_test(&args[1..]),
        Some("import") => cmd_import(&args[1..]),
        Some("publish") => cmd_publish(&args[1..]),
        Some("mcp") => mcp::run(),
        Some("--version") | Some("-V") => {
            println!(
                "diu {} (diu-kernel {})",
                env!("CARGO_PKG_VERSION"),
                diu_kernel::VERSION
            );
            ExitCode::SUCCESS
        }
        Some("--help") | Some("-h") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("diu: unknown command `{other}`\n");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "diu {} — DIU OS gene SDK (diu-kernel {})\n\n\
         USAGE:\n\
         \x20 diu new <module_id>                 scaffold a gene package\n\
         \x20 diu test [gene.json] [--tier N]     run kernel Gate 1 locally (default tier 2)\n\
         \x20 diu import [gene.json] [--tier N]   candidate-import: Gate 1 + INV-039 triple\n\
         \x20                                     (no publish, no DIU_TOKEN, no modules write)\n\
         \x20 diu publish [gene.json] --project <uuid> --engine <engine.py> [--inputs <in.json>]\n\
         \x20                                     draft + engine code + server sandbox run + publish\n\
         \x20                                     (inputs default to the ports' `default` values)\n\
         \x20 diu mcp                             MCP server on stdio for AI agents (offline,\n\
         \x20                                     read-only): claude mcp add diu -- diu mcp\n\n\
         ENV (publish only):\n\
         \x20 DIU_API     instance base URL (default {DEFAULT_API})\n\
         \x20 DIU_TOKEN   JWT bearer token (required; lives 8 h, revoked by\n\
         \x20             sign out everywhere or a password change)\n\n\
         The local gate is the byte-identical validator the server runs (diu-kernel).\n\
         `diu import` prints a candidate, never a published module. import_refused\n\
         is operational, not a scientific INVALID. Server-only checks (DOI retraction\n\
         Q-96, the sandbox run of the engine code, ownership) still apply on publish.",
        env!("CARGO_PKG_VERSION"),
        diu_kernel::VERSION,
    );
}

// ── diu new ───────────────────────────────────────────────────────────────────

fn valid_module_id(s: &str) -> bool {
    let b = s.as_bytes();
    (3..=64).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..]
            .iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// The `gene.json` skeleton `diu new` writes. Every REPLACE marker is refused by the
/// kernel Gate 1 (Q-677), so an unedited skeleton can never pass `diu test`.
fn skeleton_doc(module_id: &str) -> Value {
    json!({
        "identity": {
            "module_id": module_id,
            "version": "0.1.0",
            "title": "REPLACE: human-readable module title (≤ 120 chars)",
            "author_orcid": ""
        },
        "scientific_purpose": "REPLACE: what scientific question this gene answers and why the model form is appropriate (min 40 chars — protected block).",
        "mathematical_model": {
            "equations": ["REPLACE: governing equation(s) as KaTeX, e.g. \\frac{dN}{dt} = rN(1 - N/K)"],
            "source_doi": ""
        },
        "inputs": [
            { "key": "example_param", "data_type": "scalar", "unit": "REPLACE: physical unit (Q-97)" }
        ],
        "outputs": [
            { "key": "example_series", "data_type": "series", "unit": "REPLACE: physical unit (Q-97)" }
        ],
        "epistemic": {
            "default_type": "hypothesis",
            "max_confidence": "hypothesis"
        },
        "known_limitations": "REPLACE: domain of validity and what the model deliberately ignores (min 40 chars — protected block).",
        "verification_test": "REPLACE: one reproducible check (min 20 chars)."
    })
}

fn cmd_new(args: &[String]) -> ExitCode {
    let Some(module_id) = args.first() else {
        eprintln!("diu new: missing <module_id> (^[a-z][a-z0-9_]{{2,63}}$)");
        return ExitCode::FAILURE;
    };
    if !valid_module_id(module_id) {
        eprintln!("diu new: module_id must match ^[a-z][a-z0-9_]{{2,63}}$ (got `{module_id}`)");
        return ExitCode::FAILURE;
    }
    let dir = PathBuf::from(module_id);
    if dir.exists() {
        eprintln!("diu new: `{module_id}/` already exists");
        return ExitCode::FAILURE;
    }

    let doc = skeleton_doc(module_id);

    let readme = format!(
        "# {module_id} — DIU OS gene\n\n\
         Fill `gene.json`, then:\n\n\
         ```bash\n\
         diu test {module_id}/gene.json     # kernel Gate 1, locally\n\
         diu import {module_id}/gene.json   # candidate (D-130); not published\n\
         ```\n\n\
         Gate 1 requires (D-070 §2.5): module_id/semver/title; scientific_purpose ≥ 40 chars;\n\
         ≥ 1 equation **with `source_doi`** (a real DOI — never fabricated, Q-95); every numeric\n\
         port with a physical unit (Q-97); epistemic `default_type` ≤ `max_confidence` ≤ the\n\
         platform ceiling (`hypothesis`); known_limitations ≥ 40 chars; a verification_test;\n\
         no `REPLACE` marker left anywhere; an ORCID, if given, with a valid check digit;\n\
         port data_type one of scalar | series | matrix | string (Q-677).\n\n\
         Server-side on publish: DOI retraction list (Q-96), a server sandbox run of the engine\n\
         code, ownership; an unknown DOI is a warning (Q-677). Publish:\n\
         DIU_TOKEN=... diu publish {module_id}/gene.json --project <uuid> --engine engine.py\n"
    );

    if let Err(e) = std::fs::create_dir_all(&dir)
        .and_then(|_| {
            std::fs::write(
                dir.join("gene.json"),
                serde_json::to_string_pretty(&doc).expect("serialize skeleton") + "\n",
            )
        })
        .and_then(|_| std::fs::write(dir.join("README.md"), readme))
    {
        eprintln!("diu new: {e}");
        return ExitCode::FAILURE;
    }
    println!("created {module_id}/gene.json and {module_id}/README.md");
    println!("next: edit gene.json, then `diu test {module_id}/gene.json`");
    ExitCode::SUCCESS
}

// ── diu test ──────────────────────────────────────────────────────────────────

fn load_doc(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: invalid JSON: {e}", path.display()))
}

fn parse_path_and_flag(args: &[String], flag: &str) -> (PathBuf, Option<String>) {
    let mut path = PathBuf::from("gene.json");
    let mut value = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag && i + 1 < args.len() {
            value = Some(args[i + 1].clone());
            i += 2;
        } else {
            path = PathBuf::from(&args[i]);
            i += 1;
        }
    }
    (path, value)
}

fn cmd_test(args: &[String]) -> ExitCode {
    let (path, tier) = parse_path_and_flag(args, "--tier");
    let tier: i32 = tier.as_deref().unwrap_or("2").parse().unwrap_or(2);

    let doc = match load_doc(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("diu test: {e}");
            return ExitCode::FAILURE;
        }
    };

    let failures = validate_gate1(
        &doc,
        ValidateGate1Options {
            subscription_tier: tier,
            ..Default::default()
        },
    );

    if failures.is_empty() {
        println!("Gate 1: PASS ({}, tier {tier})", path.display());
        println!(
            "note: server-only checks still apply on publish — DOI retraction (Q-96),\n\
             the sandbox run of the engine code, ownership. Local PASS is necessary, not sufficient."
        );
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "Gate 1: FAIL ({}, tier {tier}) — {} issue(s):",
            path.display(),
            failures.len()
        );
        for f in &failures {
            eprintln!("  [{}] {}", f.block_id, f.message);
        }
        ExitCode::FAILURE
    }
}

// ── diu import (D-130 slice 1) ────────────────────────────────────────────────

struct ImportVerdict {
    passed: bool,
    module_id: String,
    version: String,
    content_hash: Result<String, String>,
    failures: Vec<Gate1Failure>,
}

fn identity_field(doc: &Value, key: &str) -> String {
    doc.get("identity")
        .and_then(|i| i.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or("-")
        .to_string()
}

/// Local candidate-import: same Gate 1 as `diu test`, plus INV-039 triple.
/// Pure — no HTTP, no env, no `modules` write. Hash is JCS→SHA-256 of the
/// parsed manifest (same algorithm as K-1, different object).
fn evaluate_import(doc: &Value, tier: i32) -> ImportVerdict {
    let failures = validate_gate1(
        doc,
        ValidateGate1Options {
            subscription_tier: tier,
            ..Default::default()
        },
    );
    ImportVerdict {
        passed: failures.is_empty(),
        module_id: identity_field(doc, "module_id"),
        version: identity_field(doc, "version"),
        content_hash: canonical_digest(doc).map_err(|e| e.to_string()),
        failures,
    }
}

fn print_triple(verdict: &ImportVerdict) {
    let hash = match &verdict.content_hash {
        Ok(h) => h.as_str(),
        Err(e) => e.as_str(),
    };
    println!("identity: {}", verdict.module_id);
    println!("revision: {}", verdict.version);
    println!("content_hash: {hash}");
}

fn cmd_import(args: &[String]) -> ExitCode {
    let (path, tier) = parse_path_and_flag(args, "--tier");
    let tier: i32 = tier.as_deref().unwrap_or("2").parse().unwrap_or(2);

    let doc = match load_doc(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("diu import: {e}");
            eprintln!("import_refused — operational, not a scientific INVALID");
            return ExitCode::FAILURE;
        }
    };

    let verdict = evaluate_import(&doc, tier);
    print_triple(&verdict);

    if verdict.passed {
        println!("Gate 1: PASS ({}, tier {tier})", path.display());
        println!("candidate ≠ published");
        println!(
            "note: Q-96 retraction is POST /api/v1/federation/verify on an instance.\n\
             The sandbox run and ownership stay on publish. Local PASS is a candidate pin, not a registry row."
        );
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "import_refused ({}, tier {tier}) — {} Gate 1 issue(s):",
            path.display(),
            verdict.failures.len()
        );
        for f in &verdict.failures {
            eprintln!("  [{}] {}", f.block_id, f.message);
        }
        eprintln!("import_refused is operational, not a scientific INVALID");
        ExitCode::FAILURE
    }
}

// ── diu publish ───────────────────────────────────────────────────────────────

/// Body of `POST /projects/:id/drafts`. A new draft starts in `intent`, like the builder
/// (server `PHASES`; an unknown phase is 400 — Q-678).
fn create_draft_body(doc: &Value) -> Value {
    json!({ "doc": doc, "phase": "intent" })
}

/// Parsed `diu publish` arguments (Q-681).
#[derive(Debug, PartialEq)]
struct PublishArgs {
    path: PathBuf,
    project: String,
    engine: PathBuf,
    inputs: Option<PathBuf>,
}

fn parse_publish_args(args: &[String]) -> Result<PublishArgs, String> {
    let mut path = PathBuf::from("gene.json");
    let (mut project, mut engine, mut inputs) = (None, None, None);
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if matches!(flag, "--project" | "--engine" | "--inputs") {
            let Some(value) = args.get(i + 1) else {
                return Err(format!("{flag} needs a value"));
            };
            match flag {
                "--project" => project = Some(value.clone()),
                "--engine" => engine = Some(PathBuf::from(value)),
                _ => inputs = Some(PathBuf::from(value)),
            }
            i += 2;
        } else {
            path = PathBuf::from(flag);
            i += 1;
        }
    }
    let project = project.ok_or("--project <uuid> is required")?;
    let engine = engine.ok_or(
        "--engine <engine.py> is required: gene.json is the passport, the engine code is a \
         separate file, and the server publishes only code it has run itself",
    )?;
    Ok(PublishArgs {
        path,
        project,
        engine,
        inputs,
    })
}

/// Inputs for the sandbox run when `--inputs` is absent: the declared port defaults —
/// the same fallback the server's determinism probe uses (`determinism_probe_inputs`).
fn default_inputs(doc: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for port in doc
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let (Some(key), Some(default)) =
            (port.get("key").and_then(Value::as_str), port.get("default"))
        {
            out.insert(key.to_string(), default.clone());
        }
    }
    Value::Object(out)
}

/// PATCH that stores the engine code byte-for-byte (publish compares its SHA-256)
/// and moves the draft to `validate`, the only phase publish accepts.
fn engine_patch_body(code: &str) -> Value {
    json!({ "engine": { "generated_code": code }, "phase": "validate" })
}

/// `POST /api/v1/sandbox/run` tied to the draft: the server records this run and
/// publish later requires it (P0-INT §3).
fn sandbox_run_body(code: &str, inputs: &Value, draft_id: &str) -> Value {
    json!({ "code": code, "inputs": inputs, "draft_id": draft_id })
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("diu publish: {msg}");
    ExitCode::FAILURE
}

/// Sentence for a session the server no longer accepts (SEC-2, D-146): the token
/// expired (8 h) or was revoked (sign out everywhere, password change or reset).
const SESSION_ENDED: &str = "token expired or revoked, sign in again \
     and set a fresh DIU_TOKEN";

/// Send one request; non-2xx becomes `Err(status + body)`, except the two
/// session-end answers, which become one plain sentence.
fn send_json(req: reqwest::blocking::RequestBuilder, what: &str) -> Result<Value, String> {
    let resp = req.send().map_err(|e| format!("{what}: {e}"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if !status.is_success() {
        // `diu publish` sends no password: any 401 is about the token.
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(format!("{what}: {SESSION_ENDED}"));
        }
        let code = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string));
        if status == reqwest::StatusCode::FORBIDDEN && code.as_deref() == Some("account_disabled") {
            return Err(format!("{what}: this account is disabled"));
        }
        return Err(format!("{what}: server refused ({status}): {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{what}: invalid response: {e}"))
}

/// `diu publish gene.json --project <uuid> --engine engine.py [--inputs inputs.json]`
///
/// The same path as the Module Builder, step by step: draft (`intent`) → engine code +
/// `validate` → a server sandbox run of that exact code → publish. The server re-runs
/// every gate and is authoritative; this command only drives it.
fn cmd_publish(args: &[String]) -> ExitCode {
    let a = match parse_publish_args(args) {
        Ok(a) => a,
        Err(e) => return fail(e),
    };
    let doc = match load_doc(&a.path) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    // Read verbatim: no trim, no newline fix-up — the server hashes the exact string.
    let code = match std::fs::read_to_string(&a.engine) {
        Ok(c) if !c.trim().is_empty() => c,
        Ok(_) => return fail(format!("{}: engine file is empty", a.engine.display())),
        Err(e) => return fail(format!("{}: {e}", a.engine.display())),
    };
    let inputs = match &a.inputs {
        None => default_inputs(&doc),
        Some(p) => match std::fs::read_to_string(p)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
        {
            Ok(v) if v.is_object() => v,
            Ok(_) => return fail(format!("{}: inputs must be a JSON object", p.display())),
            Err(e) => return fail(format!("{}: {e}", p.display())),
        },
    };

    // Local kernel gate first: no server round-trip for a passport the same code rejects.
    let failures = validate_gate1(&doc, ValidateGate1Options::default());
    if !failures.is_empty() {
        eprintln!("diu publish: local Gate 1 FAIL — fix these first (`diu test`):");
        for f in &failures {
            eprintln!("  [{}] {}", f.block_id, f.message);
        }
        return ExitCode::FAILURE;
    }

    let Ok(token) = std::env::var("DIU_TOKEN") else {
        return fail("DIU_TOKEN env var (JWT) is required");
    };
    let api = std::env::var("DIU_API").unwrap_or_else(|_| DEFAULT_API.to_string());
    let api = api.trim_end_matches('/');
    let project = &a.project;
    let client = match reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(180))
        .build()
    {
        Ok(c) => c,
        Err(e) => return fail(e),
    };

    // 1. draft
    let draft = match send_json(
        client
            .post(format!("{api}/api/v1/projects/{project}/drafts"))
            .bearer_auth(&token)
            .json(&create_draft_body(&doc)),
        "create draft",
    ) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let Some(draft_id) = draft
        .get("draft_id")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return fail("create draft: no draft_id in response");
    };
    println!("draft created: {draft_id}");
    let draft_url = format!("{api}/api/v1/projects/{project}/drafts/{draft_id}");

    // 2. engine code + validate
    if let Err(e) = send_json(
        client
            .patch(&draft_url)
            .bearer_auth(&token)
            .json(&engine_patch_body(&code)),
        "store engine code",
    ) {
        return fail(e);
    }

    // 3. server sandbox run of exactly this code
    let run = match send_json(
        client
            .post(format!("{api}/api/v1/sandbox/run"))
            .bearer_auth(&token)
            .json(&sandbox_run_body(&code, &inputs, &draft_id)),
        "sandbox run",
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("diu publish: the draft stays as {draft_id}; fix the engine and run again");
            return fail(e);
        }
    };
    println!(
        "sandbox run: ok in {} ms (inputs {})",
        run.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
        inputs
    );

    // 4. publish — the server re-runs Gate 1, the retraction list, the ledger check
    match send_json(
        client
            .post(format!("{draft_url}/publish"))
            .bearer_auth(&token),
        "publish",
    ) {
        Ok(v) => {
            let field = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("-").to_string();
            println!(
                "published: {} {} ({}, determinism {})",
                field("module_id"),
                field("version"),
                field("visibility"),
                field("determinism_class")
            );
            for w in v
                .get("warnings")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                println!(
                    "warning [{}]: {}",
                    w.get("code").and_then(Value::as_str).unwrap_or("-"),
                    w.get("message").and_then(Value::as_str).unwrap_or("")
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("diu publish: the draft stays as {draft_id}");
            fail(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One canned HTTP answer on a local port; returns the base URL.
    fn one_shot_server(status_line: &'static str, body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let reply = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
        });
        format!("http://{addr}")
    }

    /// SEC-2 (D-146): an expired or revoked DIU_TOKEN gets one plain sentence,
    /// not a raw status line.
    #[test]
    fn sec2_revoked_or_expired_token_says_sign_in_again() {
        let url = one_shot_server(
            "401 Unauthorized",
            r#"{"error":"auth","message":"token expired or revoked, sign in again"}"#,
        );
        let client = reqwest::blocking::Client::new();
        let err = send_json(
            client
                .post(format!("{url}/api/v1/projects/p/drafts"))
                .bearer_auth("old"),
            "create draft",
        )
        .unwrap_err();
        assert!(
            err.contains("token expired or revoked, sign in again"),
            "{err}"
        );
        assert!(err.contains("DIU_TOKEN"), "{err}");
    }

    #[test]
    fn sec2_disabled_account_is_named() {
        let url = one_shot_server(
            "403 Forbidden",
            r#"{"error":"account_disabled","message":"this account is disabled"}"#,
        );
        let client = reqwest::blocking::Client::new();
        let err =
            send_json(client.post(format!("{url}/x")).bearer_auth("t"), "publish").unwrap_err();
        assert!(err.contains("account is disabled"), "{err}");
    }

    /// A 403 that is not about the session (tier gate) keeps the server's text.
    #[test]
    fn sec2_other_refusals_unchanged() {
        let url = one_shot_server(
            "403 Forbidden",
            r#"{"error":"tier","message":"Laboratory tier required"}"#,
        );
        let client = reqwest::blocking::Client::new();
        let err =
            send_json(client.post(format!("{url}/x")).bearer_auth("t"), "publish").unwrap_err();
        assert!(err.contains("server refused (403 Forbidden)"), "{err}");
        assert!(err.contains("Laboratory tier required"), "{err}");
    }

    #[test]
    fn scaffold_skeleton_fails_gate1_until_filled() {
        // The skeleton must NOT pass Gate 1 as-is: placeholders are not science.
        // (empty source_doi with a declared equation → Q-95.)
        let doc = json!({
            "identity": { "module_id": "abc_gene", "version": "0.1.0", "title": "T", "author_orcid": "" },
            "scientific_purpose": "x",
            "mathematical_model": { "equations": ["x=1"], "source_doi": "" },
            "inputs": [], "outputs": [],
            "epistemic": { "default_type": "hypothesis", "max_confidence": "hypothesis" },
            "known_limitations": "x",
            "verification_test": "x"
        });
        let failures = validate_gate1(&doc, ValidateGate1Options::default());
        assert!(failures.iter().any(|f| f.message.contains("Q-95")));
    }

    /// Q-678 (P0-INT-3 A2) — the server only knows these phases
    /// (`apps/api-gateway/src/routes/module_drafts.rs` `PHASES`); anything else is 400.
    #[test]
    fn q678_publish_creates_draft_in_a_phase_the_server_accepts() {
        const SERVER_PHASES: [&str; 5] = ["intent", "structure", "math", "build", "validate"];
        let body = create_draft_body(&json!({}));
        let phase = body["phase"].as_str().unwrap_or("");
        assert!(
            SERVER_PHASES.contains(&phase),
            "phase `{phase}` → server 400"
        );
        assert_eq!(
            phase, "intent",
            "a new draft starts where the builder starts"
        );
    }

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// Q-681 — publish needs the engine code; gene.json is the passport, not the code.
    #[test]
    fn q681_publish_without_engine_is_refused_locally() {
        let err = parse_publish_args(&argv(&["gene.json", "--project", "p"])).unwrap_err();
        assert!(err.contains("--engine"), "{err}");
        let err = parse_publish_args(&argv(&["gene.json", "--engine", "e.py"])).unwrap_err();
        assert!(err.contains("--project"), "{err}");
    }

    #[test]
    fn q681_publish_args_parse_in_any_order() {
        let a = parse_publish_args(&argv(&[
            "--engine",
            "engine.py",
            "my/gene.json",
            "--project",
            "uuid-1",
            "--inputs",
            "in.json",
        ]))
        .unwrap();
        assert_eq!(
            a,
            PublishArgs {
                path: PathBuf::from("my/gene.json"),
                project: "uuid-1".into(),
                engine: PathBuf::from("engine.py"),
                inputs: Some(PathBuf::from("in.json")),
            }
        );
        let a = parse_publish_args(&argv(&["--project", "u", "--engine", "e.py"])).unwrap();
        assert_eq!(a.path, PathBuf::from("gene.json"));
        assert_eq!(a.inputs, None);
    }

    /// Same fallback as the server's determinism probe: port defaults.
    #[test]
    fn q681_default_inputs_are_port_defaults() {
        let doc = json!({ "inputs": [
            { "key": "r", "data_type": "scalar", "unit": "1/year", "default": 1.5 },
            { "key": "K", "data_type": "scalar", "unit": "individuals" }
        ]});
        assert_eq!(default_inputs(&doc), json!({ "r": 1.5 }));
    }

    /// The code goes to the server byte-for-byte: publish compares its SHA-256.
    #[test]
    fn q681_engine_code_is_sent_verbatim() {
        let code = "def run(inputs):\n    return {'x': 1}\n\n";
        let patch = engine_patch_body(code);
        assert_eq!(patch["engine"]["generated_code"], code);
        assert_eq!(patch["phase"], "validate");
        let run = sandbox_run_body(code, &json!({ "r": 1.5 }), "d-1");
        assert_eq!(
            run,
            json!({ "code": code, "inputs": { "r": 1.5 }, "draft_id": "d-1" })
        );
    }

    /// Q-677 — the REAL skeleton, with only ORCID and DOI filled in, still fails: every
    /// REPLACE marker is a Gate 1 failure. Before Q-677 this document passed Gate 1.
    #[test]
    fn q677_real_skeleton_with_ids_only_still_fails() {
        assert!(
            !validate_gate1(&skeleton_doc("my_gene"), ValidateGate1Options::default()).is_empty()
        );
        let mut doc = skeleton_doc("my_gene");
        doc["identity"]["author_orcid"] = json!("0000-0002-1825-0097");
        doc["mathematical_model"]["source_doi"] = json!("10.1126/science.171.3969.385");
        let failures = validate_gate1(&doc, ValidateGate1Options::default());
        let replace = failures
            .iter()
            .filter(|f| f.message.contains("REPLACE"))
            .count();
        assert_eq!(replace, 7, "{failures:?}");
    }

    #[test]
    fn module_id_rule_matches_kernel_gate() {
        assert!(valid_module_id("my_gene_1"));
        assert!(!valid_module_id("My_gene"));
        assert!(!valid_module_id("x"));
    }

    pub(crate) fn valid_import_doc() -> Value {
        json!({
            "identity": {
                "module_id": "test_module_x",
                "version": "0.1.0",
                "title": "Test module",
                "author_orcid": "0000-0002-1825-0097"
            },
            "scientific_purpose": "A".repeat(40),
            "mathematical_model": {
                "equations": ["x = 1"],
                "source_doi": "10.1126/science.171.3969.385"
            },
            "inputs": [{ "key": "r", "data_type": "scalar", "unit": "1/time" }],
            "outputs": [{ "key": "n", "data_type": "series", "unit": "count" }],
            "epistemic": { "default_type": "hypothesis", "max_confidence": "hypothesis" },
            "known_limitations": "B".repeat(40),
            "verification_test": "Check output at defaults."
        })
    }

    // D-130 §7.1 — filled scaffold passes; hash is 64 hex, same as kernel digest.
    #[test]
    fn import_valid_gene_passes_with_manifest_hash() {
        let doc = valid_import_doc();
        let v = evaluate_import(&doc, 2);
        assert!(v.passed, "{:?}", v.failures);
        assert_eq!(v.module_id, "test_module_x");
        assert_eq!(v.version, "0.1.0");
        let hash = v.content_hash.expect("JCS digest");
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, canonical_digest(&doc).unwrap());
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    // D-130 §7.2 — missing source_doi at equations = same Q-95 class as `diu test`.
    #[test]
    fn import_missing_source_doi_is_q95_same_as_test() {
        let mut doc = valid_import_doc();
        doc["mathematical_model"]["source_doi"] = json!("");
        let imported = evaluate_import(&doc, 2);
        let tested = validate_gate1(
            &doc,
            ValidateGate1Options {
                subscription_tier: 2,
                ..Default::default()
            },
        );
        assert!(!imported.passed);
        assert_eq!(imported.failures.len(), tested.len());
        assert!(imported.failures.iter().any(|f| f.message.contains("Q-95")));
        assert_eq!(
            imported
                .failures
                .iter()
                .map(|f| &f.message)
                .collect::<Vec<_>>(),
            tested.iter().map(|f| &f.message).collect::<Vec<_>>()
        );
    }

    // D-130 §7.3 — numeric port without unit = Q-97.
    #[test]
    fn import_numeric_port_without_unit_is_q97() {
        let mut doc = valid_import_doc();
        doc["outputs"] = json!([{ "key": "n", "data_type": "series" }]);
        let v = evaluate_import(&doc, 2);
        assert!(!v.passed);
        assert!(v.failures.iter().any(|f| f.message.contains("Q-97")));
    }

    // D-130 §7.4 — import is file+kernel only: no token, no HTTP, no modules write.
    #[test]
    fn import_does_not_require_token_or_publish() {
        let v = evaluate_import(&valid_import_doc(), 2);
        assert!(v.passed);
        // evaluate_import has no std::env / reqwest / SQL. DIU_TOKEN is publish-only.
    }

    // D-130 §7.5 — two evaluations of the same bytes (and key-reordered twin) share a hash.
    #[test]
    fn import_same_bytes_same_content_hash() {
        let a = valid_import_doc();
        let b = valid_import_doc();
        let va = evaluate_import(&a, 2);
        let vb = evaluate_import(&b, 2);
        assert_eq!(
            va.content_hash.as_ref().unwrap(),
            vb.content_hash.as_ref().unwrap()
        );

        let reordered = json!({
            "verification_test": a["verification_test"],
            "known_limitations": a["known_limitations"],
            "epistemic": a["epistemic"],
            "outputs": a["outputs"],
            "inputs": a["inputs"],
            "mathematical_model": a["mathematical_model"],
            "scientific_purpose": a["scientific_purpose"],
            "identity": a["identity"]
        });
        let vr = evaluate_import(&reordered, 2);
        assert_eq!(
            va.content_hash.as_ref().unwrap(),
            vr.content_hash.as_ref().unwrap()
        );
    }
}
