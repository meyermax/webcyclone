export interface Todo {
  id: string;
  path: string;
  line: number;
  text: string;
}

export function findTodos(path: string, text: string): Todo[] {
  const todos: Todo[] = [];
  text.split(/\r\n|\r|\n/).forEach((line, index) => {
    const at = line.indexOf("TODO");
    if (at >= 0) {
      todos.push({ id: `${path}:${index}`, path, line: index, text: line.slice(at).trim() });
    }
  });
  return todos;
}
