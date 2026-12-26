//! The sessions of the agents besides Claude Code (L39, LG-137, LG-148, docs/decisions/0212): what the command line of each
//! needs so that the agent has the server of MCP of this process for this session only. Nothing is written into the settings
//! of an agent nor into the project; an agent whose program takes no server for one run starts as it is, and the person
//! gives it the settings of [`mcp_settings`] once.

use std::path::Path;

use serde_json::{Value, json};

use crate::claude_session::{File, SERVER, Session, mcp_server};

/// The names of the agents, as they are in the history of changes of the configuration.
pub const CODEX: &str = "codex";
pub const JUNIE: &str = "junie";
pub const GEMINI: &str = "gemini";
pub const COPILOT: &str = "copilot";
pub const CURSOR: &str = "cursor";

/// Where the folder of the servers is for Junie, under the folder of its session.
const SERVERS: &str = "mcp";

/// How the program of an agent gets the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Settings of the command line, for one run: `-c key=value`, a value of TOML.
    Overrides,
    /// A folder with the file `mcp.json`, named on the command line.
    Folder,
    /// Its own settings only.
    Itself,
}

/// `None`: it is Claude Code, or an agent that is started as one.
pub fn way_of(agent: &str) -> Option<Way> {
    match agent {
        CODEX => Some(Way::Overrides),
        JUNIE => Some(Way::Folder),
        GEMINI | COPILOT | CURSOR => Some(Way::Itself),
        _ => None,
    }
}

/// The arguments that give the server to the program, before the ones of the person. `folder` is the one of [`files`].
pub fn arguments(way: Way, session: &Session, folder: &Path) -> Vec<String> {
    match way {
        Way::Overrides => {
            let server = mcp_server(session);
            // A string and a list of strings of JSON are ones of TOML too.
            let mut settings = vec![("command", server["command"].to_string())];
            settings.push(("args", server["args"].to_string()));
            if let Some(environment) = server["env"].as_object() {
                let pairs = environment
                    .iter()
                    .map(|(name, value)| format!("{name} = {value}"));
                let pairs: Vec<String> = pairs.collect();
                settings.push(("env", format!("{{ {} }}", pairs.join(", "))));
            }
            let settings = settings.into_iter().flat_map(|(name, value)| {
                [
                    "-c".to_owned(),
                    format!("mcp_servers.{SERVER}.{name}={value}"),
                ]
            });
            settings.collect()
        }
        Way::Folder => {
            let servers = folder.join(SERVERS).to_string_lossy().into_owned();
            vec!["--mcp-location".to_owned(), servers]
        }
        Way::Itself => Vec::new(),
    }
}

/// The files of the folder of a session.
pub fn files(session: &Session) -> Vec<File> {
    let settings = json!({ "mcpServers": { SERVER: mcp_server(session) } });
    vec![File {
        path: format!("{SERVERS}/mcp.json"),
        text: pretty(&settings),
        executable: false,
    }]
}

/// What a person puts into the settings of an agent once: the server of MCP of the program at `executable`, which finds the
/// project by the directory the agent runs in.
pub fn mcp_settings(executable: &Path) -> String {
    let server = json!({ "command": executable.to_string_lossy(), "args": ["ctl", "mcp"] });
    pretty(&json!({ "mcpServers": { SERVER: server } }))
}

fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session<'a>(agent: &'a str, config: Option<&'a Path>) -> Session<'a> {
        Session {
            data_dir: Path::new("/data"),
            project: Path::new("/work/my \"shop\""),
            agent,
            executable: Path::new("/opt/WebCyclone/webcyclone"),
            config_dir_variable: config,
            version: "0.0.1",
        }
    }

    /// LG-137, LG-148: Codex gets the server by its command line, Junie by a folder, each value read back as it was.
    #[test]
    fn l39_lg137_the_server_for_one_session() {
        let config = Path::new("/config dir");
        let codex = session(CODEX, Some(config));
        let given = arguments(way_of(CODEX).unwrap(), &codex, Path::new("/folder"));
        assert_eq!(given.len(), 6);
        assert!(given.iter().step_by(2).all(|flag| flag == "-c"));
        let value = |name: &str| {
            let prefix = format!("mcp_servers.webcyclone.{name}=");
            let found = given.iter().find_map(|one| one.strip_prefix(&prefix));
            found.unwrap().to_owned()
        };
        assert_eq!(value("command"), r#""/opt/WebCyclone/webcyclone""#);
        assert_eq!(
            value("args"),
            r#"["ctl","--project","/work/my \"shop\"","--agent","codex","mcp"]"#
        );
        assert_eq!(value("env"), r#"{ WEBCYCLONE_CONFIG_DIR = "/config dir" }"#);

        let junie = session(JUNIE, None);
        let given = arguments(way_of(JUNIE).unwrap(), &junie, Path::new("/folder"));
        assert_eq!(given, ["--mcp-location", "/folder/mcp"]);
        let files = files(&junie);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "mcp/mcp.json");
        let written: Value = serde_json::from_str(&files[0].text).unwrap();
        let server = &written["mcpServers"]["webcyclone"];
        assert_eq!(server["command"], "/opt/WebCyclone/webcyclone");
        assert_eq!(server["args"][4], "junie");

        assert_eq!(way_of(GEMINI), Some(Way::Itself));
        assert!(arguments(Way::Itself, &session(GEMINI, None), Path::new("/folder")).is_empty());
        assert_eq!(way_of("claude-code"), None);
    }

    /// LG-148: the settings for any other agent name no project and no secret.
    #[test]
    fn l39_lg148_the_settings_of_the_server() {
        let text = mcp_settings(Path::new("/opt/webcyclone"));
        let settings: Value = serde_json::from_str(&text).unwrap();
        let server = json!({"command": "/opt/webcyclone", "args": ["ctl", "mcp"]});
        assert_eq!(settings, json!({"mcpServers": {"webcyclone": server}}));
    }
}
