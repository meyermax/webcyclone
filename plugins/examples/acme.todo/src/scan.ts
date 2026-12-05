// The files of the project: walked with `project.readDirectory`, read with `documents.read`. Both need the
// permission to read the files of the project (PL-14), which plugin.toml asks for; without it they throw
// `permissions.not-granted`.
import { ApiError, documents, project, type DirectoryEntry } from "webcyclone:plugin";

/** Folders of tools and packages rather than of the code of the user; and every name that starts with a dot. */
const SKIPPED = new Set(["node_modules", "dist", "build", "out", "coverage", "target"]);
/** Languages of data, not of code: no marks are looked for there. */
const NOT_CODE = new Set(["plaintext", "json"]);
/** At most this many files in one look at the project. */
export const MOST_FILES = 2000;

/** What a look at the files found. */
export interface Found {
  /** The texts of the files of code, by path: the open ones with the edits that are not saved. */
  texts: Map<string, string>;
  /** The first error of a service and what it was about; the other files were read. */
  problem?: { path: string; error: ApiError };
  /** There were more files than `MOST_FILES`: only that many were read. */
  partial: boolean;
}

/** Whether marks are looked for in the file: by its language, which the core tells by the name. */
export function isCode(path: string): boolean {
  return !NOT_CODE.has(documents.languageOf(path));
}

/** Reads the files of code of the whole project. */
export async function lookAtProject(): Promise<Found> {
  const found: Found = { texts: new Map(), partial: false };
  const files: string[] = [];
  const folders = [""];
  for (let folder = folders.pop(); folder !== undefined && !found.partial; folder = folders.pop()) {
    let entries: DirectoryEntry[];
    try {
      entries = await project.readDirectory(folder);
    } catch (error) {
      remember(found, folder, error);
      continue;
    }
    for (const entry of entries) {
      // A link is skipped: it may lead to a folder that is read already, or outside of the project.
      if (entry.name.startsWith(".") || entry.symbolicLink) {
        continue;
      }
      const path = folder === "" ? entry.name : `${folder}/${entry.name}`;
      if (entry.kind === "directory" && !SKIPPED.has(entry.name)) {
        folders.push(path);
      } else if (entry.kind === "file" && isCode(path)) {
        files.push(path);
      }
    }
    found.partial = files.length > MOST_FILES;
  }
  for (const path of files.slice(0, MOST_FILES)) {
    await readInto(found, path);
  }
  return found;
}

/** Reads these files again; a file that is not there any more is not in `texts`. */
export async function lookAtFiles(paths: readonly string[]): Promise<Found> {
  const found: Found = { texts: new Map(), partial: false };
  for (const path of paths) {
    if (isCode(path)) {
      await readInto(found, path);
    }
  }
  return found;
}

async function readInto(found: Found, path: string): Promise<void> {
  try {
    found.texts.set(path, await documents.read(path));
  } catch (error) {
    // Gone since it was listed, not text, too big for the editor: nothing to show. Anything else is told.
    const quiet = ["documents.not-found", "documents.not-text", "documents.too-big"];
    if (!(error instanceof ApiError && quiet.includes(error.code))) {
      remember(found, path, error);
    }
  }
}

function remember(found: Found, path: string, error: unknown): void {
  if (found.problem !== undefined) {
    return;
  }
  const failure =
    error instanceof ApiError
      ? error
      : new ApiError({ code: "acme.todo.failed", message: String(error), fix: "report it to the author of the plugin" });
  found.problem = { path, error: failure };
}
