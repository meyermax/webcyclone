//! What Docker has, as the tool window shows it (R30, RN-107): the containers by their projects of Compose, the images, the
//! volumes and the networks.

use std::collections::BTreeSet;

use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::{ActionIcon, Icon},
        tool_windows::TreeNode,
    },
    docker::{Container, Image, Named, OfCompose, State},
};

/// What the program said last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Things {
    pub containers: Vec<Container>,
    pub images: Vec<Image>,
    pub volumes: Vec<Named>,
    pub networks: Vec<Named>,
}

/// What a row of the window is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thing {
    /// A project of Compose, by its name.
    Project(String),
    /// By its id.
    Container(String),
    Image(String),
    Volume(String),
    Network(String),
}

/// The first level.
const CONTAINERS: &str = "containers";
const IMAGES: &str = "images";
const VOLUMES: &str = "volumes";
const NETWORKS: &str = "networks";
/// What the rows of Docker begin with in the window Services (R20).
pub const IN_SERVICES: &str = "docker\n";
/// The row that says why there is nothing.
pub const NOTE: &str = "note";
/// The row under it with what the program wrote.
const SAID: &str = "said";

/// The rows that say why there is nothing. That nobody answers at the socket is said in words of ours: what the program
/// writes of it is long and is about the socket.
pub fn why(reason: &str) -> Vec<TreeNode> {
    let said = reason.to_lowercase();
    let silent = ["connect to the docker", "connect to podman"];
    if !silent.iter().any(|words| said.contains(words)) {
        return vec![TreeNode::new(NOTE, reason)];
    }
    let words = t!("editor.docker.not_running").into_owned();
    vec![TreeNode::new(NOTE, words), TreeNode::new(SAID, reason)]
}

impl Thing {
    /// The id of its row; no name of Docker has a line break.
    pub fn id(&self) -> String {
        match self {
            Self::Project(name) => format!("project\n{name}"),
            Self::Container(id) => format!("container\n{id}"),
            Self::Image(id) => format!("image\n{id}"),
            Self::Volume(name) => format!("volume\n{name}"),
            Self::Network(name) => format!("network\n{name}"),
        }
    }

    /// `id`: of a row of the window Docker, or of the one of the window Services ([`IN_SERVICES`]).
    pub fn of(id: &str) -> Option<Self> {
        let id = id.strip_prefix(IN_SERVICES).unwrap_or(id);
        let (kind, own) = id.split_once('\n')?;
        let own = own.to_owned();
        Some(match kind {
            "project" => Self::Project(own),
            "container" => Self::Container(own),
            "image" => Self::Image(own),
            "volume" => Self::Volume(own),
            "network" => Self::Network(own),
            _ => return None,
        })
    }

    /// What Docker calls it: for the clipboard and for the question before it goes.
    pub fn name(&self, things: &Things) -> String {
        match self {
            Self::Container(id) => {
                let container = things.container(id);
                container.map_or_else(|| id.clone(), |it| it.name.clone())
            }
            Self::Image(id) => {
                let image = things.images.iter().find(|image| image.id == *id);
                image.map_or_else(|| id.clone(), |it| it.name.clone())
            }
            Self::Project(name) | Self::Volume(name) | Self::Network(name) => name.clone(),
        }
    }
}

impl Things {
    pub fn container(&self, id: &str) -> Option<&Container> {
        self.containers.iter().find(|container| container.id == id)
    }

    /// The containers of a service of a file of Compose, by the whole path of the file.
    pub fn of_service<'a>(
        &'a self,
        file: &'a str,
        service: &'a str,
    ) -> impl Iterator<Item = &'a Container> {
        self.containers.iter().filter(move |container| {
            let of = container.compose.as_ref();
            of.is_some_and(|of| of.service == service && of.files.iter().any(|own| own == file))
        })
    }

    pub fn nodes(&self, parent: Option<&str>) -> Vec<TreeNode> {
        match parent {
            None => self.top(),
            Some(CONTAINERS) => {
                let own = self.containers.iter().filter(|it| it.compose.is_none());
                own.map(container).collect()
            }
            Some(IMAGES) => self.images.iter().map(image).collect(),
            Some(VOLUMES) => {
                let volumes = self.volumes.iter();
                volumes
                    .map(|it| named(Thing::Volume(it.name.clone()), it))
                    .collect()
            }
            Some(NETWORKS) => {
                let networks = self.networks.iter();
                networks
                    .map(|it| named(Thing::Network(it.name.clone()), it))
                    .collect()
            }
            Some(id) => match Thing::of(id) {
                Some(Thing::Project(name)) => {
                    let is_of = |of: &OfCompose| of.project == name;
                    let own = self.containers.iter();
                    let own = own.filter(|it| it.compose.as_ref().is_some_and(is_of));
                    own.map(container).collect()
                }
                _ => Vec::new(),
            },
        }
    }

    fn top(&self) -> Vec<TreeNode> {
        let projects = self.containers.iter().filter_map(|it| it.compose.as_ref());
        let projects: BTreeSet<&str> = projects.map(|of| of.project.as_str()).collect();
        let projects = projects.into_iter().map(|name| {
            let own = self.containers.iter().filter(|it| {
                let of = it.compose.as_ref();
                of.is_some_and(|of| of.project == name)
            });
            let states: Vec<State> = own.map(|it| it.state).collect();
            let running = states.iter().filter(|it| **it == State::Running).count();
            let all = states.len();
            TreeNode {
                detail: Some(
                    t!("editor.docker.running_of", count = running, all = all).into_owned(),
                ),
                icon: Some(Icon::Action(ActionIcon::Project)),
                expandable: true,
                expanded: true,
                ..TreeNode::new(Thing::Project(name.to_owned()).id(), name)
            }
        });
        let alone = self.containers.iter().filter(|it| it.compose.is_none());
        let group = |id: &str, title: String, count: usize, is_open| TreeNode {
            detail: Some(count.to_string()),
            icon: Some(Icon::Directory),
            expandable: count > 0,
            expanded: is_open,
            ..TreeNode::new(id, title)
        };
        let groups = [
            group(
                CONTAINERS,
                t!("editor.docker.containers").into_owned(),
                alone.count(),
                true,
            ),
            group(
                IMAGES,
                t!("editor.docker.images").into_owned(),
                self.images.len(),
                false,
            ),
            group(
                VOLUMES,
                t!("editor.docker.volumes").into_owned(),
                self.volumes.len(),
                false,
            ),
            group(
                NETWORKS,
                t!("editor.docker.networks").into_owned(),
                self.networks.len(),
                false,
            ),
        ];
        projects.chain(groups).collect()
    }
}

fn container(container: &Container) -> TreeNode {
    let of = container.compose.as_ref();
    let label = of.map_or(&container.name, |of| &of.service);
    let ports = container
        .ports
        .iter()
        .map(|port| format!("localhost:{port}"));
    let said = [container.image.clone(), container.status.clone()].into_iter();
    let said = said.filter(|said| !said.is_empty()).chain(ports);
    TreeNode {
        detail: Some(said.collect::<Vec<_>>().join(" · ")),
        icon: Some(Icon::Action(match container.state {
            State::Running => ActionIcon::Run,
            State::Paused => ActionIcon::Sleeping,
            State::Restarting => ActionIcon::Refresh,
            State::Stopped => ActionIcon::Stop,
        })),
        ..TreeNode::new(Thing::Container(container.id.clone()).id(), label.as_str())
    }
}

fn image(image: &Image) -> TreeNode {
    TreeNode {
        detail: Some(image.size.clone()).filter(|size| !size.is_empty()),
        icon: Some(Icon::Action(ActionIcon::Package)),
        ..TreeNode::new(Thing::Image(image.id.clone()).id(), image.name.as_str())
    }
}

fn named(thing: Thing, named: &Named) -> TreeNode {
    TreeNode {
        detail: Some(named.driver.clone()).filter(|driver| !driver.is_empty()),
        ..TreeNode::new(thing.id(), named.name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::{
        api::texts::Label,
        docker::{containers, images},
    };

    use super::*;

    fn things() -> Things {
        let said = concat!(
            r#"{"ID":"a","Names":"shop-api-1","Image":"shop-api","State":"running","Status":"Up 1 minute","Ports":"0.0.0.0:3000->3000/tcp","Labels":"com.docker.compose.project=shop,com.docker.compose.service=api,com.docker.compose.project.config_files=/w/compose.yaml"}"#,
            "\n",
            r#"{"ID":"b","Names":"shop-db-1","Image":"postgres","State":"exited","Status":"Exited (0)","Labels":"com.docker.compose.project=shop,com.docker.compose.service=db,com.docker.compose.project.config_files=/w/compose.yaml"}"#,
            "\n",
            r#"{"ID":"c","Names":"old","Image":"nginx","State":"exited","Status":""}"#,
        );
        Things {
            containers: containers(said),
            images: images(r#"{"ID":"i","Repository":"node","Tag":"22","Size":"1GB"}"#),
            ..Things::default()
        }
    }

    fn rows(nodes: &[TreeNode]) -> Vec<String> {
        let nodes = nodes.iter().map(|node| {
            let Label::Data(label) = &node.label else {
                panic!("a text of the resources");
            };
            format!("{label} | {}", node.detail.as_deref().unwrap_or_default())
        });
        nodes.collect()
    }

    /// R30, RN-107: that nobody answers at the socket is said in words of ours above the ones of the program; whatever
    /// else it says stands alone.
    #[test]
    fn r30_rn107_docker_that_does_not_run_is_said_first() {
        let new = "failed to connect to the docker API at unix:///var/run/docker.sock; check if the path is correct";
        let old =
            "Cannot connect to the Docker daemon at unix:///x.sock. Is the docker daemon running?";
        for reason in [new, old, "Error: unable to connect to Podman socket"] {
            let nodes = why(reason);
            assert_eq!(
                rows(&nodes),
                [
                    "Docker is not running | ".to_owned(),
                    format!("{reason} | ")
                ]
            );
            assert_ne!(nodes[0].id, nodes[1].id);
            assert!(nodes.iter().all(|node| Thing::of(&node.id).is_none()));
        }
        assert_eq!(rows(&why("permission denied")), ["permission denied | "]);
    }

    /// R30, RN-107: the containers of Compose are under their project by their services, the others under Containers.
    #[test]
    fn r30_rn107_the_rows() {
        let things = things();
        let top = things.nodes(None);
        let expected = [
            "shop | 1 of 2 running",
            "Containers | 1",
            "Images | 1",
            "Volumes | 0",
            "Networks | 0",
        ];
        assert_eq!(rows(&top), expected);
        let expected = [
            "api | shop-api · Up 1 minute · localhost:3000",
            "db | postgres · Exited (0)",
        ];
        assert_eq!(rows(&things.nodes(Some(&top[0].id))), expected);
        assert_eq!(rows(&things.nodes(Some(CONTAINERS))), ["old | nginx"]);
        assert_eq!(rows(&things.nodes(Some(IMAGES))), ["node:22 | 1GB"]);
        assert!(!top[3].expandable && things.nodes(Some(VOLUMES)).is_empty());
    }

    /// R30, RN-108: a service of a file has its containers, by the path of the file; a row says what it is about.
    #[test]
    fn r30_rn108_the_containers_of_a_service() {
        let things = things();
        let of = |file: &str, service: &str| -> Vec<String> {
            let own = things.of_service(file, service);
            own.map(|it| it.id.clone()).collect()
        };
        assert_eq!(of("/w/compose.yaml", "db"), ["b"]);
        assert!(of("/other/compose.yaml", "db").is_empty());
        for thing in [
            Thing::Project("shop".into()),
            Thing::Container("a".into()),
            Thing::Image("i".into()),
            Thing::Volume("v".into()),
            Thing::Network("n".into()),
        ] {
            assert_eq!(Thing::of(&thing.id()), Some(thing));
        }
        assert_eq!(Thing::of(IMAGES), None);
        assert_eq!(Thing::Container("a".into()).name(&things), "shop-api-1");
        assert_eq!(Thing::Image("i".into()).name(&things), "node:22");
    }
}
