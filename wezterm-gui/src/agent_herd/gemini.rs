use crate::agent_herd::claude::session_is_live;
use crate::agent_herd::vendor::{
    AgentVendor, SessionOrigin, SessionRoot, SessionSource, VendorSession,
};
use crate::agent_herd::HerdStatus;
use std::path::{Path, PathBuf};

fn gemini_sessions_dir(home: &Path) -> PathBuf {
    home.join(".gemini")
}

fn session_files(dir: &Path) -> Vec<PathBuf> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |ext| ext == "json"))
        .collect()
}

pub struct GeminiDetector;

impl SessionSource for GeminiDetector {
    fn vendor(&self) -> AgentVendor {
        AgentVendor::Gemini
    }

    fn collect_sessions(&self, root: &SessionRoot) -> Vec<VendorSession> {
        let home = root.home.as_path();
        let dir = gemini_sessions_dir(home);
        let files = session_files(&dir);
        let mut sessions = Vec::new();
        for file in files {
            if let Ok(data) = std::fs::read_to_string(&file) {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&data) {
                    let pid = match json.get("pid").and_then(|v| v.as_u64()) {
                        Some(pid) if pid <= u32::MAX as u64 => pid as u32,
                        // No usable pid means we cannot verify liveness; skip
                        // this session rather than show a phantom row.
                        _ => continue,
                    };
                    if !session_is_live(root, pid, &file) {
                        continue;
                    }
                    let session_id = json
                        .get("session_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let cwd = json
                        .get("cwd")
                        .and_then(|v| v.as_str())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| dir.clone());
                    let name = json
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let status = json
                        .get("status")
                        .and_then(|v| v.as_str())
                        .and_then(|s| match s {
                            "busy" | "running" | "thinking" => Some(HerdStatus::Working),
                            "idle" | "done" => Some(HerdStatus::Idle),
                            "waiting" => Some(HerdStatus::Blocked),
                            _ => None,
                        })
                        .unwrap_or(HerdStatus::Unknown);
                    sessions.push(VendorSession {
                        retry_error: None,
                        origin: SessionOrigin::Host,
                        home: None,
                        pane_hint: None,
                        pid,
                        // This store does not distinguish harness-spawned
                        // sessions from interactive ones.
                        interactive: true,
                        vendor: AgentVendor::Gemini,
                        // This store exposes no turn boundary; freshness is all it has.
                        turn: crate::agent_herd::TurnState::Unknown,
                        session_id,
                        cwd,
                        project_root: None,
                        name,
                        model: None,
                        status,
                        blocked_reason: None,
                        started_at: None,
                        status_changed_at: None,
                        subagents: Vec::new(),
                        activity: None,
                        input_tokens: None,
                        output_tokens: None,
                        context_percent: None,
                        last_turn_at: None,
                        cost: None,
                    });
                }
            }
        }
        sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, contents).unwrap();
    }

    fn session_json(pid: u32) -> String {
        format!(r#"{{"pid":{pid},"session_id":"sess-{pid}","cwd":"/repo","status":"busy"}}"#)
    }

    #[test]
    fn a_session_whose_process_is_gone_is_dropped() {
        let temp = tempfile::tempdir().unwrap();
        // Implausibly high pid: something genuinely dead to reject.
        let dead = 0x7fff_fff0u32;
        write(
            &temp.path().join(".gemini").join("dead.json"),
            &session_json(dead),
        );
        assert!(GeminiDetector
            .collect_sessions(&SessionRoot::host(temp.path()))
            .is_empty());
    }

    #[test]
    fn a_session_whose_process_is_alive_is_returned() {
        let temp = tempfile::tempdir().unwrap();
        let me = std::process::id();
        write(
            &temp.path().join(".gemini").join("live.json"),
            &session_json(me),
        );
        let sessions = GeminiDetector.collect_sessions(&SessionRoot::host(temp.path()));
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].pid, me);
    }
}
