//! What a server of SonarQube is asked (L30, docs/decisions/0209): who has the token, the analyses of a project, the issues
//! and the places to review of one, its quality gate. Only questions: nothing on the server changes.

use std::sync::Arc;

use serde_json::Value;
use webcyclone_plugin_api::{Host, processes::Processes};

use super::{Account, Analysis, Condition, Gate, Issue, Kind, Of, Spot};
use crate::review::{
    http::{self, Body, Method, Request, Response},
    server::{Trouble, escaped},
};

/// The most that a server gives in a page, and how many pages are read: whoever has more issues looks at the new ones.
const PAGE: usize = 500;
const PAGES: usize = 4;
/// So many projects are in a list.
const LISTED: usize = 50;

pub(super) struct Server {
    address: String,
    token: String,
    /// Servers before the version 10 take a token only as the name of a person.
    is_bearer: bool,
    processes: Arc<dyn Processes>,
}

/// What was found, and how many the server has in all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) issues: Vec<Issue>,
    pub(super) total: usize,
}

impl Server {
    pub(super) fn new(account: &Account, token: String, host: &Host) -> Self {
        Self {
            address: account.address.clone(),
            token,
            is_bearer: account.is_bearer,
            processes: host.processes.clone(),
        }
    }

    /// The name of the person who has the token. A server that does not take it may answer as to a stranger.
    pub(super) async fn me(&self) -> Result<String, Trouble> {
        let me = self.ask("users/current", &[]).await?;
        match me["isLoggedIn"].as_bool() {
            Some(true) => {
                let name = me["name"].as_str().or(me["login"].as_str());
                Ok(name.unwrap_or_default().to_owned())
            }
            Some(false) => Err(Trouble::WrongToken),
            None => Err(Trouble::Unreadable),
        }
    }

    /// The projects with these words in their names: the key and the name.
    pub(super) async fn projects(&self, words: &str) -> Result<Vec<(String, String)>, Trouble> {
        let mut asked = vec![("qualifiers", "TRK".to_owned()), ("ps", LISTED.to_string())];
        // The server wants two letters at least.
        if words.trim().chars().count() > 1 {
            asked.push(("q", words.trim().to_owned()));
        }
        let found = self.ask("components/search", &asked).await?;
        let found = found["components"].as_array().ok_or(Trouble::Unreadable)?;
        let projects = found.iter().filter_map(|project| {
            let key = project["key"].as_str()?;
            let name = project["name"].as_str().unwrap_or(key);
            Some((key.to_owned(), name.to_owned()))
        });
        Ok(projects.collect())
    }

    /// The analysis that is about a branch: the one of its merge request, its own one, or the one of the main branch.
    pub(super) async fn analysis(
        &self,
        project: &str,
        branch: Option<&str>,
        request: Option<u64>,
    ) -> Result<Analysis, Trouble> {
        let asked = [("project", project.to_owned())];
        // A server without merge requests does not know the question.
        let requests = match self.ask("project_pull_requests/list", &asked).await {
            Err(Trouble::NotFound | Trouble::Refused { .. }) => Value::Null,
            requests => requests?,
        };
        if let Some(found) = of_a_request(&requests, branch, request) {
            return Ok(found);
        }
        let branches = self.ask("project_branches/list", &asked).await?;
        of_a_branch(&branches, branch).ok_or(Trouble::NotFound)
    }

    pub(super) async fn gate(&self, project: &str, of: &Of) -> Result<Gate, Trouble> {
        let mut asked = vec![("projectKey", project.to_owned())];
        asked.extend(of.asked());
        let found = self.ask("qualitygates/project_status", &asked).await?;
        gate(&found).ok_or(Trouble::Unreadable)
    }

    /// The open issues; `only_new`: of the new code. The names of the project differ between the versions of the server, and
    /// a name that it does not know is nothing to it.
    pub(super) async fn issues(
        &self,
        project: &str,
        of: &Of,
        only_new: bool,
    ) -> Result<Found, Trouble> {
        let mut asked = vec![
            ("componentKeys", project.to_owned()),
            ("components", project.to_owned()),
            ("resolved", "false".to_owned()),
        ];
        asked.extend(of.asked());
        // Everything of a merge request is new.
        if only_new && !matches!(of, Of::Request(_)) {
            asked.push(("inNewCodePeriod", "true".to_owned()));
        }
        self.pages("issues/search", "issues", asked, |found| {
            issue(project, found)
        })
        .await
    }

    /// The places that somebody has to look at for the safety of the program.
    pub(super) async fn hotspots(
        &self,
        project: &str,
        of: &Of,
        only_new: bool,
    ) -> Result<Found, Trouble> {
        let mut asked = vec![
            ("projectKey", project.to_owned()),
            ("project", project.to_owned()),
            ("status", "TO_REVIEW".to_owned()),
        ];
        asked.extend(of.asked());
        if only_new && !matches!(of, Of::Request(_)) {
            asked.push(("inNewCodePeriod", "true".to_owned()));
        }
        self.pages("hotspots/search", "hotspots", asked, |found| {
            hotspot(project, found)
        })
        .await
    }

    async fn pages(
        &self,
        path: &str,
        name: &str,
        mut asked: Vec<(&'static str, String)>,
        read: impl Fn(&Value) -> Option<Issue>,
    ) -> Result<Found, Trouble> {
        asked.push(("ps", PAGE.to_string()));
        let mut found = Found::default();
        for page in 1..=PAGES {
            asked.push(("p", page.to_string()));
            let answer = self.ask(path, &asked).await?;
            asked.pop();
            let items = answer[name].as_array().ok_or(Trouble::Unreadable)?;
            found.issues.extend(items.iter().filter_map(&read));
            let total = answer["paging"]["total"]
                .as_u64()
                .or(answer["total"].as_u64());
            found.total = usize::try_from(total.unwrap_or_default()).unwrap_or(usize::MAX);
            if items.len() < PAGE {
                break;
            }
        }
        found.total = found.total.max(found.issues.len());
        Ok(found)
    }

    async fn ask(&self, path: &str, asked: &[(&'static str, String)]) -> Result<Value, Trouble> {
        let asked = asked.iter();
        let asked = asked.map(|(name, value)| format!("{name}={}", escaped(value)));
        let asked = asked.collect::<Vec<_>>().join("&");
        let mut request = Request {
            method: Method::Get,
            address: format!("{}/api/{path}?{asked}", self.address),
            headers: vec![("Accept", "application/json".into())],
            user: None,
            body: Body::Nothing,
        };
        match self.is_bearer {
            true => {
                let header = ("Authorization", format!("Bearer {}", self.token));
                request.headers.push(header);
            }
            false => request.user = Some((self.token.clone(), String::new())),
        }
        answer(http::send(&self.processes, request).await?)
    }
}

impl Of {
    /// How a question names the analysis.
    fn asked(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Request(number) => Some(("pullRequest", number.clone())),
            Self::Branch(name) => Some(("branch", name.clone())),
            // The one that a question without a name is about; some servers have no other one.
            Self::Main(_) => None,
        }
    }
}

fn answer(response: Response) -> Result<Value, Trouble> {
    let value = serde_json::from_slice::<Value>(&response.body);
    let words = || {
        let value = value.as_ref().ok()?;
        let errors = value["errors"].as_array()?.iter();
        let words: Vec<&str> = errors.filter_map(|error| error["msg"].as_str()).collect();
        Some(words.join("; "))
    };
    match response.status {
        200..=299 => value.map_err(|_| Trouble::Unreadable),
        // The page of a login.
        300..=399 => Err(Trouble::Unreadable),
        401 => Err(Trouble::WrongToken),
        403 => Err(Trouble::Forbidden(words().unwrap_or_default())),
        404 => Err(Trouble::NotFound),
        status => Err(Trouble::Refused {
            status,
            words: words().unwrap_or_default(),
        }),
    }
}

fn analysis(of: Of, found: &Value) -> Analysis {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    Analysis {
        of,
        commit: text(&found["commit"]["sha"]),
        date: text(&found["analysisDate"]),
    }
}

/// The merge request with this number, or from this branch.
fn of_a_request(found: &Value, branch: Option<&str>, request: Option<u64>) -> Option<Analysis> {
    let requests = found["pullRequests"].as_array()?;
    let number = request.map(|number| number.to_string());
    let by_number = requests
        .iter()
        .find(|found| number.is_some() && found["key"].as_str() == number.as_deref());
    let by_branch = || {
        let branch = branch?;
        // The newest one of a branch that had several.
        let of_it = requests.iter().filter(|found| found["branch"] == branch);
        of_it.max_by_key(|found| found["analysisDate"].as_str())
    };
    let found = by_number.or_else(by_branch)?;
    let key = found["key"].as_str()?.to_owned();
    Some(analysis(Of::Request(key), found))
}

fn of_a_branch(found: &Value, branch: Option<&str>) -> Option<Analysis> {
    let branches = found["branches"].as_array()?;
    let is_main = |found: &&Value| found["isMain"] == true;
    let own = branches
        .iter()
        .find(|found| branch.is_some_and(|branch| found["name"] == branch) && !is_main(found));
    if let Some(own) = own {
        let name = own["name"].as_str()?.to_owned();
        return Some(analysis(Of::Branch(name), own));
    }
    let main = branches.iter().find(is_main)?;
    let name = main["name"].as_str()?.to_owned();
    Some(analysis(Of::Main(name), main))
}

fn gate(found: &Value) -> Option<Gate> {
    let status = &found["projectStatus"];
    let conditions = status["conditions"].as_array().into_iter().flatten();
    let failed = conditions.filter(|condition| condition["status"] == "ERROR");
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let failed = failed.map(|condition| Condition {
        metric: text(&condition["metricKey"]),
        is_at_least: condition["comparator"] == "LT",
        wanted: text(&condition["errorThreshold"]),
        actual: text(&condition["actualValue"]),
    });
    Some(Gate {
        // A project that was never analysed with a gate has `NONE`.
        is_passed: match status["status"].as_str()? {
            "OK" | "WARN" => Some(true),
            "ERROR" => Some(false),
            _ => None,
        },
        failed: failed.collect(),
    })
}

/// The path of a file in the project of the server: `shop:src/a.ts`; an issue of the whole project has none.
fn path_of(project: &str, component: &Value) -> Option<String> {
    let path = component.as_str()?.strip_prefix(project)?;
    path.strip_prefix(':').map(str::to_owned)
}

/// The place in the text that was analysed: the lines from zero, the columns in UTF-16.
fn spot(found: &Value) -> Option<Spot> {
    let number = |value: &Value| u32::try_from(value.as_u64()?).ok();
    let range = &found["textRange"];
    if let (Some(first), Some(last)) = (number(&range["startLine"]), number(&range["endLine"])) {
        return Some(Spot {
            first: first.checked_sub(1)?,
            from: number(&range["startOffset"]).unwrap_or_default(),
            last: last.checked_sub(1)?,
            to: number(&range["endOffset"]),
        });
    }
    let line = number(&found["line"])?.checked_sub(1)?;
    Some(Spot {
        first: line,
        from: 0,
        last: line,
        to: None,
    })
}

/// How bad an issue is, from the worst: the servers from the version 10 say it by what it harms.
fn level(found: &Value) -> u8 {
    let level = |word: &str| match word {
        "BLOCKER" => 0,
        "CRITICAL" | "HIGH" => 1,
        "MAJOR" | "MEDIUM" => 2,
        "MINOR" | "LOW" => 3,
        _ => 4,
    };
    let impacts = found["impacts"].as_array().into_iter().flatten();
    let impacts = impacts.filter_map(|impact| impact["severity"].as_str());
    let worst = impacts.map(level).min();
    worst.unwrap_or_else(|| level(found["severity"].as_str().unwrap_or_default()))
}

fn issue(project: &str, found: &Value) -> Option<Issue> {
    let kind = match found["type"].as_str() {
        Some("BUG") => Kind::Bug,
        Some("VULNERABILITY") => Kind::Vulnerability,
        // A server of an old version gives them here too.
        Some("SECURITY_HOTSPOT") => return None,
        _ => Kind::Smell,
    };
    Some(Issue {
        key: found["key"].as_str()?.to_owned(),
        rule: found["rule"].as_str().unwrap_or_default().to_owned(),
        path: path_of(project, &found["component"])?,
        spot: spot(found),
        message: found["message"].as_str().unwrap_or_default().to_owned(),
        level: level(found),
        kind,
    })
}

fn hotspot(project: &str, found: &Value) -> Option<Issue> {
    Some(Issue {
        key: found["key"].as_str()?.to_owned(),
        rule: found["ruleKey"].as_str().unwrap_or_default().to_owned(),
        path: path_of(project, &found["component"])?,
        spot: spot(found),
        message: found["message"].as_str().unwrap_or_default().to_owned(),
        level: match found["vulnerabilityProbability"].as_str() {
            Some("HIGH") => 1,
            Some("MEDIUM") => 2,
            _ => 3,
        },
        kind: Kind::Hotspot,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// L30, LG-104: the analysis of the merge request of the branch, else the one of the branch, else of the main one.
    #[test]
    fn l30_which_analysis_a_branch_has() {
        let requests = json!({"pullRequests": [
            {"key": "11", "branch": "card", "analysisDate": "2026-12-01T10:00:00+0000", "commit": {"sha": "a1"}},
            {"key": "12", "branch": "card", "analysisDate": "2026-12-02T10:00:00+0000", "commit": {"sha": "a2"}},
            {"key": "13", "branch": "other"},
        ]});
        let of = |branch, number| of_a_request(&requests, branch, number);
        let found = of(Some("card"), None).unwrap();
        assert_eq!(found.of, Of::Request("12".into()));
        assert_eq!(found.commit.as_deref(), Some("a2"));
        assert_eq!(
            of(Some("card"), Some(13)).unwrap().of,
            Of::Request("13".into())
        );
        assert_eq!(of(Some("main"), None), None);
        assert_eq!(of_a_request(&Value::Null, Some("card"), None), None);

        let branches = json!({"branches": [
            {"name": "main", "isMain": true, "commit": {"sha": "m"}}, {"name": "card", "isMain": false},
        ]});
        let of = |branch| of_a_branch(&branches, branch).unwrap().of;
        assert_eq!(of(Some("card")), Of::Branch("card".into()));
        assert_eq!(of(Some("main")), Of::Main("main".into()));
        assert_eq!(of(None), Of::Main("main".into()));
        assert_eq!(of_a_branch(&json!({"branches": []}), None), None);
    }

    /// L30: an issue with its place, as an old server and as a new one say how bad it is.
    #[test]
    fn l30_an_issue_as_the_server_says_it() {
        let found = json!({
            "key": "AY1", "rule": "typescript:S1481", "component": "shop:src/a.ts", "line": 3, "type": "CODE_SMELL",
            "severity": "MINOR", "message": "Remove it.",
            "textRange": {"startLine": 3, "endLine": 4, "startOffset": 6, "endOffset": 7},
        });
        let read = issue("shop", &found).unwrap();
        let spot = Spot {
            first: 2,
            from: 6,
            last: 3,
            to: Some(7),
        };
        assert_eq!(
            (read.path.as_str(), read.spot, read.level),
            ("src/a.ts", Some(spot), 3)
        );
        assert_eq!(read.kind, Kind::Smell);
        let mut worse = found.clone();
        worse["impacts"] = json!([{"severity": "LOW"}, {"severity": "HIGH"}]);
        worse["type"] = "BUG".into();
        worse["textRange"] = Value::Null;
        let read = issue("shop", &worse).unwrap();
        let spot = Spot {
            first: 2,
            from: 0,
            last: 2,
            to: None,
        };
        assert_eq!(
            (read.kind, read.level, read.spot),
            (Kind::Bug, 1, Some(spot))
        );
        // Of the project itself, and of another project with a longer name.
        worse["component"] = "shop".into();
        assert_eq!(issue("shop", &worse), None);
        worse["component"] = "shopping:src/a.ts".into();
        assert_eq!(issue("shop", &worse), None);
    }

    #[test]
    fn l30_a_quality_gate_and_what_fails_it() {
        let found = json!({"projectStatus": {"status": "ERROR", "conditions": [
            {"status": "OK", "metricKey": "new_bugs"},
            {"status": "ERROR", "metricKey": "new_coverage", "comparator": "LT", "errorThreshold": "80", "actualValue": "61.2"},
        ]}});
        let condition = Condition {
            metric: "new_coverage".into(),
            is_at_least: true,
            wanted: "80".into(),
            actual: "61.2".into(),
        };
        let expected = Gate {
            is_passed: Some(false),
            failed: vec![condition],
        };
        assert_eq!(gate(&found), Some(expected));
        let none = gate(&json!({"projectStatus": {"status": "NONE"}})).unwrap();
        assert_eq!(none.is_passed, None);
        assert_eq!(gate(&json!({})), None);
    }

    #[test]
    fn l30_why_the_server_does_not_answer() {
        let of = |status, body: &str| {
            answer(Response {
                status,
                headers: Vec::new(),
                body: body.into(),
            })
        };
        assert_eq!(of(401, ""), Err(Trouble::WrongToken));
        assert_eq!(of(404, "{}"), Err(Trouble::NotFound));
        let said = "{\"errors\": [{\"msg\": \"Insufficient privileges\"}]}";
        assert_eq!(
            of(403, said),
            Err(Trouble::Forbidden("Insufficient privileges".into()))
        );
        assert_eq!(of(200, "<html>"), Err(Trouble::Unreadable));
        // It sends to its page of the login.
        assert_eq!(of(302, ""), Err(Trouble::Unreadable));
    }
}
