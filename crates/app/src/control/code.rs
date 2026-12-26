//! `code.*` (L12, docs/decisions/0212): what the language servers of a project know about a name. The provider of the
//! language is asked as the editor asks it (`core::Calls`); a file that no editor has is given as a document of the version
//! 0, which the plugin of the servers shows its server for the time of the question.
//!
//! The main thread finds the project, the name of the file and the open document; the texts are read, the servers are waited
//! for and the answer is made on a thread of the executor (AR-4). A place outside of the project — by its name or by its
//! real path — and one in a file with passwords and keys is not given.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use webcyclone_control_api::{
    Call, Handlers, Pending,
    code::{
        CodeCall, CodeCalls, CodeCallsAnswer, CodeCallsInput, CodePlace, CodeSymbol,
        CodeSymbolAnswer, CodeSymbolInput, CodeUsages, CodeUsagesAnswer, CodeUsagesInput,
        Direction, limit, place_in, refusals, shown,
    },
    table::Spec,
};
use webcyclone_core::{
    Calls, ErrorCode, ProjectPaths, ProjectTurns,
    api::{
        code_insight::{CallDirection, Hierarchy},
        documents::{Document, Documents, Indentation},
        errors::ApiError,
        languages::{Location, Target},
        secret_files::is_secret,
        text::{Position, Range},
    },
};
use webcyclone_ui::State;

use super::{diagnostics::SERVERS_WAIT, inside, project};
use crate::program;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<CodeSymbol>(|cx, call, input: CodeSymbolInput| {
        let CodeSymbolInput {
            path,
            line,
            name,
            character,
        } = input;
        let asked = asked(
            cx,
            &call,
            CodeSymbol::METHOD.name,
            (path, line, name, character),
        );
        answered(cx, call, asked, |asked| async move { asked.symbol().await })
    });
    handlers.long::<CodeUsages>(|cx, call, input: CodeUsagesInput| {
        let method = CodeUsages::METHOD.name;
        let place = (input.path, input.line, input.name, input.character);
        let asked = limit(method, input.limit)
            .and_then(|limit| Ok((asked(cx, &call, method, place)?, limit)));
        answered(cx, call, asked, |(asked, limit)| async move {
            asked.usages(limit).await
        })
    });
    handlers.long::<CodeCalls>(|cx, call, input: CodeCallsInput| {
        let method = CodeCalls::METHOD.name;
        let place = (input.path, input.line, input.name, input.character);
        let direction = input.direction.unwrap_or_default();
        let asked = limit(method, input.limit)
            .and_then(|limit| Ok((asked(cx, &call, method, place)?, limit)));
        answered(cx, call, asked, move |(asked, limit)| async move {
            asked.calls(direction, limit).await
        })
    });
}

/// Works for the answer off the main thread, unless the call ended meanwhile.
pub(super) fn answered<A, T, F>(
    cx: &mut State,
    call: Call,
    asked: Result<A, ApiError>,
    work: impl FnOnce(A) -> F + Send + 'static,
) -> Pending<T>
where
    A: Send + 'static,
    T: Send + 'static,
    F: Future<Output = Result<T, ApiError>> + Send,
{
    let asked = match asked {
        Ok(asked) => asked,
        Err(error) => return Pending::ready(Err(error)),
    };
    let (reply, pending) = Pending::reply();
    program::spawn(cx, async move {
        let work = work(asked);
        // An agent that gave up asks nothing more of the server: the question goes with the future.
        let gone = async {
            call.cancelled().await;
            None
        };
        let done = async { Some(work.await) };
        if let Some(answer) = futures_lite::future::or(done, gone).await {
            reply.send(answer);
        }
    });
    pending
}

/// A name in a file, and whom to ask about it.
pub(super) struct Asked {
    method: &'static str,
    /// The path as the agent gave it, and the name of the project of the file.
    given: String,
    path: String,
    line: u32,
    name: Option<String>,
    character: Option<u32>,
    /// The document, when an editor has it.
    open: Option<Document>,
    calls: Calls,
    documents: Arc<dyn Documents>,
    paths: Arc<ProjectPaths>,
    turns: Option<(ProjectTurns, PathBuf)>,
}

pub(super) type Place = (String, u32, Option<String>, Option<u32>);

pub(super) fn asked(
    cx: &mut State,
    call: &Call,
    method: &'static str,
    (given, line, name, character): Place,
) -> Result<Asked, ApiError> {
    let app = project::with_documents(cx, call)?;
    let path = app.paths.name(&given)?;
    if !inside::by_name(&path) || is_secret(&path) {
        return Err(refusals::outside_root(method, &given));
    }
    // The servers of the project that wait start as if it were shown (docs/decisions/0119).
    let turns = app.services.background.turns();
    let turns = turns.filter(ProjectTurns::is_starting).map(|turns| {
        turns.want_all();
        let root = call.project().unwrap_or(std::path::Path::new(""));
        (turns, root.to_path_buf())
    });
    let open = app.documents.store().documents().into_iter();
    let open = open.into_iter().find(|document| document.path == path);
    Ok(Asked {
        method,
        given,
        path,
        line,
        name,
        character,
        open,
        calls: app.calls.clone(),
        documents: app.host.documents.clone(),
        paths: app.paths.clone(),
        turns,
    })
}

/// The answer of a provider; what no provider can say is a refusal of the port.
type Said<T> = Result<T, ApiError>;

impl Asked {
    /// The document and the place of the name in it, once the servers of the project have started.
    pub(super) async fn place(&mut self) -> Said<(Document, Position)> {
        if let Some((turns, root)) = self.turns.take()
            && !turns.settled_within(SERVERS_WAIT).await
        {
            return Err(webcyclone_control_api::project::starting(&root));
        }
        if !inside::by_real_path(&self.paths, &self.path) {
            return Err(refusals::outside_root(self.method, &self.given));
        }
        let text = self.documents.text(self.path.clone());
        let (document, text) = match (self.open.take(), text) {
            (Some(open), Some(text)) => {
                let version = text.version;
                (Document { version, ..open }, text.text)
            }
            _ => {
                let text = self.documents.read(self.path.clone()).await?;
                let document = Document {
                    path: self.path.clone(),
                    language: self.documents.language_of(self.path.clone()),
                    version: 0,
                    indentation: Indentation {
                        size: 4,
                        tabs: false,
                    },
                };
                (document, text)
            }
        };
        let name = self.name.as_deref();
        let character = place_in(self.method, &text, self.line, name, self.character)?;
        Ok((document, Position::new(self.line, character)))
    }

    /// Nobody for the language of the file is a refusal with what to do.
    pub(super) fn refused(&self, error: ApiError) -> ApiError {
        match error.code == ErrorCode::LanguagesNoProvider.as_str() {
            true => refusals::no_provider(self.method, &self.given, &error),
            false => error,
        }
    }

    async fn located(
        &self,
        document: &Document,
        at: Position,
        target: Target,
    ) -> Said<Vec<Location>> {
        let request = self.calls.locate(document, at, target);
        let request = request.map_err(|error| self.refused(error))?;
        let answer = request.await?;
        Ok(answer.map(|answer| answer.value).unwrap_or_default())
    }

    async fn symbol(mut self) -> Said<CodeSymbolAnswer> {
        let (document, at) = self.place().await?;
        // The declaration first: the question waits for a server that is starting, the one of the hover does not.
        let declared = self.located(&document, at, Target::Declaration).await?;
        let hover = match self.calls.hover(&document, at) {
            Ok(request) => request.await?,
            // A server without it still says where the name is declared.
            Err(_) => None,
        };
        let all = declared.len();
        let declarations = Lines::of(&self).places(declared, usize::MAX).await.0;
        Ok(CodeSymbolAnswer {
            documentation: hover.map(|answer| answer.value.contents),
            outside: u32::try_from(all - declarations.len()).unwrap_or(u32::MAX),
            declarations,
        })
    }

    async fn usages(mut self, limit: usize) -> Said<CodeUsagesAnswer> {
        let (document, at) = self.place().await?;
        let used = self.located(&document, at, Target::Usages).await?;
        let (usages, truncated) = Lines::of(&self).places(used, limit).await;
        Ok(CodeUsagesAnswer { usages, truncated })
    }

    async fn calls(mut self, direction: Direction, limit: usize) -> Said<CodeCallsAnswer> {
        let (document, at) = self.place().await?;
        let start = self
            .calls
            .prepare_hierarchy(&document, at, Hierarchy::Calls);
        let start = start.map_err(|error| self.refused(error))?.await?;
        let direction = match direction {
            Direction::Incoming => CallDirection::Incoming,
            Direction::Outgoing => CallDirection::Outgoing,
        };
        let mut lines = Lines::of(&self);
        let mut functions = Vec::new();
        let items = start.iter().flat_map(|answer| &answer.value);
        for item in items {
            let provider = start.as_ref().map_or("", |answer| &answer.provider);
            let level = self
                .calls
                .hierarchy_calls(provider, &item.data, direction)?;
            for call in level.await? {
                let Some(declaration) = lines.place(call.item.location).await else {
                    continue;
                };
                if functions.len() == limit {
                    return Ok(CodeCallsAnswer {
                        functions,
                        truncated: true,
                    });
                }
                functions.push(CodeCall {
                    name: call.item.name,
                    detail: call.item.detail,
                    declaration,
                    calls: call.places.into_iter().map(Into::into).collect(),
                });
            }
        }
        Ok(CodeCallsAnswer {
            functions,
            truncated: false,
        })
    }
}

/// The lines of the places of an answer: each file is read once.
struct Lines {
    documents: Arc<dyn Documents>,
    paths: Arc<ProjectPaths>,
    /// `None`: the file is not for the agent, or cannot be read.
    read: HashMap<String, Option<Vec<String>>>,
}

impl Lines {
    fn of(asked: &Asked) -> Self {
        Self {
            documents: asked.documents.clone(),
            paths: asked.paths.clone(),
            read: HashMap::new(),
        }
    }

    async fn line(&mut self, path: &str, line: u32) -> Option<String> {
        if !self.read.contains_key(path) {
            let is_given = inside::by_name(path)
                && !is_secret(path)
                && inside::by_real_path(&self.paths, path);
            let text = match is_given {
                true => self.documents.read(path.to_owned()).await.ok(),
                false => None,
            };
            let lines = text.map(|text| text.split('\n').map(shown).collect());
            self.read.insert(path.to_owned(), lines);
        }
        let lines = self.read.get(path)?.as_ref()?;
        // The file may have fewer by now.
        let line = usize::try_from(line).ok().and_then(|line| lines.get(line));
        Some(line.cloned().unwrap_or_default())
    }

    async fn place(&mut self, location: Location) -> Option<CodePlace> {
        let Location { path, range } = location;
        let text = self.line(&path, range.start.line).await?;
        Some(CodePlace {
            range: range.into(),
            path,
            text,
        })
    }

    /// The places of the project, each once, by path and place; whether there were more than `limit`.
    async fn places(mut self, mut found: Vec<Location>, limit: usize) -> (Vec<CodePlace>, bool) {
        let start = |range: &Range| (range.start.line, range.start.character);
        found.sort_by(|a, b| (&a.path, start(&a.range)).cmp(&(&b.path, start(&b.range))));
        found.dedup();
        let mut places = Vec::new();
        for location in found {
            if let Some(place) = self.place(location).await {
                if places.len() == limit {
                    return (places, true);
                }
                places.push(place);
            }
        }
        (places, false)
    }
}
