//! What the program `docker` says it has (R30, RN-107): a line of JSON for each container, image, volume and network
//! (`--format '{{json .}}'`). A line that is no such thing is left out: every version of the program says more than is
//! read here.

use std::collections::BTreeMap;

use serde_json::Value;

/// The labels that Compose gives its containers.
const PROJECT: &str = "com.docker.compose.project";
const SERVICE: &str = "com.docker.compose.service";
const FILES: &str = "com.docker.compose.project.config_files";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    Running,
    Paused,
    /// It starts again and again.
    Restarting,
    /// It ended, or was never started.
    Stopped,
}

/// The project of Compose that made a container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfCompose {
    pub project: String,
    pub service: String,
    /// The files it was made of, by their whole paths.
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: State,
    /// `Up 3 minutes (healthy)`, as the program says it.
    pub status: String,
    /// The ports of this computer that lead into it, each once.
    pub ports: Vec<u16>,
    pub compose: Option<OfCompose>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    /// `node:22`; the id of one without a name.
    pub name: String,
    pub size: String,
}

/// A volume or a network, by its name and its driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub name: String,
    pub driver: String,
}

fn lines(said: &str) -> impl Iterator<Item = Value> {
    let lines = said.lines().filter(|line| !line.trim().is_empty());
    lines.filter_map(|line| serde_json::from_str(line).ok())
}

fn text(value: &Value, name: &str) -> Option<String> {
    let text = value.get(name)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// `a=1,b=2`; a value may have commas of its own, such as the files of Compose.
fn labels(said: &str) -> BTreeMap<String, String> {
    let mut labels: Vec<(String, String)> = Vec::new();
    for piece in said.split(',') {
        match piece.split_once('=') {
            Some((name, value)) if !name.contains(['/', ' ']) => {
                labels.push((name.to_owned(), value.to_owned()));
            }
            _ => {
                if let Some((_, value)) = labels.last_mut() {
                    value.push(',');
                    value.push_str(piece);
                }
            }
        }
    }
    labels.into_iter().collect()
}

/// `0.0.0.0:3000->3000/tcp, [::]:3000->3000/tcp, 5432/tcp`.
fn ports(said: &str) -> Vec<u16> {
    let mut ports = Vec::new();
    for port in said.split(", ").filter_map(|port| port.split_once("->")) {
        let outer = port.0.rsplit(':').next().unwrap_or_default();
        // `8000-8002->8000-8002/tcp`.
        let first = outer.split('-').next().unwrap_or_default();
        if let Ok(port) = first.parse()
            && !ports.contains(&port)
        {
            ports.push(port);
        }
    }
    ports
}

/// `docker ps --all`.
pub fn containers(said: &str) -> Vec<Container> {
    let containers = lines(said).filter_map(|value| {
        let labels = labels(&text(&value, "Labels").unwrap_or_default());
        let label = |name: &str| labels.get(name).cloned();
        let compose = label(PROJECT).zip(label(SERVICE));
        let names = text(&value, "Names")?;
        let status = text(&value, "Status").unwrap_or_default();
        let state = text(&value, "State").unwrap_or_default();
        Some(Container {
            id: text(&value, "ID")?,
            // The others are the names that containers give each other.
            name: names.split(',').next().unwrap_or(&names).to_owned(),
            image: text(&value, "Image").unwrap_or_default(),
            state: match state.as_str() {
                "running" => State::Running,
                "paused" => State::Paused,
                "restarting" => State::Restarting,
                // Before version 20 only the status says it.
                "" if status.starts_with("Up") => State::Running,
                _ => State::Stopped,
            },
            status,
            ports: ports(&text(&value, "Ports").unwrap_or_default()),
            compose: compose.map(|(project, service)| OfCompose {
                project,
                service,
                files: label(FILES)
                    .map(|files| files.split(',').map(str::to_owned).collect())
                    .unwrap_or_default(),
            }),
        })
    });
    containers.collect()
}

/// `docker image ls`.
pub fn images(said: &str) -> Vec<Image> {
    let images = lines(said).filter_map(|value| {
        let id = text(&value, "ID")?;
        let name = text(&value, "Repository").filter(|name| name != "<none>");
        let tag = text(&value, "Tag").filter(|tag| tag != "<none>");
        let name = match (name, tag) {
            (Some(name), Some(tag)) => format!("{name}:{tag}"),
            (Some(name), None) => name,
            (None, _) => id.clone(),
        };
        Some(Image {
            id,
            name,
            size: text(&value, "Size").unwrap_or_default(),
        })
    });
    images.collect()
}

/// `docker volume ls`, `docker network ls`.
pub fn named(said: &str) -> Vec<Named> {
    let all = lines(said).filter_map(|value| {
        Some(Named {
            name: text(&value, "Name")?,
            driver: text(&value, "Driver").unwrap_or_default(),
        })
    });
    all.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R30, RN-107: the containers with their state, their ports and their project of Compose.
    #[test]
    fn r30_rn107_the_containers() {
        let said = concat!(
            r#"{"ID":"a1","Names":"shop-api-1,shop/api","Image":"shop-api","State":"running","Status":"Up 3 minutes (healthy)","Ports":"0.0.0.0:3000->3000/tcp, [::]:3000->3000/tcp, 9229/tcp","Labels":"com.docker.compose.service=api,com.docker.compose.project=shop,com.docker.compose.project.config_files=/w/compose.yaml,/w/compose.dev.yaml,/w/a=b/more.yaml,x=1"}"#,
            "\n\nWARNING: something\n",
            r#"{"ID":"b2","Names":"old","Image":"nginx","State":"exited","Status":"Exited (0) 2 days ago","Ports":"","Labels":""}"#,
            "\n",
            r#"{"ID":"c3","Names":"older","Image":"nginx","Status":"Up 1 second","Ports":"127.0.0.1:8000-8002->8000-8002/tcp"}"#,
        );
        let all = containers(said);
        let first = &all[0];
        assert_eq!(
            (first.name.as_str(), first.state),
            ("shop-api-1", State::Running)
        );
        assert_eq!(first.ports, [3000]);
        let compose = first.compose.as_ref().unwrap();
        assert_eq!(
            (compose.project.as_str(), compose.service.as_str()),
            ("shop", "api")
        );
        assert_eq!(
            compose.files,
            ["/w/compose.yaml", "/w/compose.dev.yaml", "/w/a=b/more.yaml"]
        );
        let others = all[1..]
            .iter()
            .map(|it| (it.state, it.ports.clone(), it.compose.is_none()));
        let expected = [
            (State::Stopped, vec![], true),
            (State::Running, vec![8000], true),
        ];
        assert_eq!(others.collect::<Vec<_>>(), expected);
        assert!(containers("Cannot connect to the Docker daemon").is_empty());
    }

    /// R30, RN-107: the images with their tags, one without a name by its id; the volumes and the networks.
    #[test]
    fn r30_rn107_the_images_and_the_others() {
        let said = "{\"ID\":\"i1\",\"Repository\":\"node\",\"Tag\":\"22\",\"Size\":\"1.1GB\"}\n{\"ID\":\"i2\",\"Repository\":\"<none>\",\"Tag\":\"<none>\"}\n";
        let names = images(said)
            .into_iter()
            .map(|image| (image.name, image.size));
        let expected =
            [("node:22", "1.1GB"), ("i2", "")].map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(names.collect::<Vec<_>>(), expected);
        let volume = "{\"Name\":\"shop_data\",\"Driver\":\"local\"}\n{}\n";
        assert_eq!(named(volume).len(), 1);
        assert_eq!(named(volume)[0].name, "shop_data");
    }
}
