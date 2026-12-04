// The guest of variant A': the whole tree-sitter runtime, one grammar and its highlight query inside one WASM
// module that the plugin host runs (wasmtime 51, with epochs and a memory limit). The host gives the text and
// the edits and asks for the captures of a byte range; it never runs code of the grammar natively.
//
// Built by ../build-grammars.sh with the clang of wasi-sdk 34. GRAMMAR is the name of the language function.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "tree_sitter/api.h"

#define EXPORT(name) __attribute__((export_name(#name)))

const TSLanguage *GRAMMAR(void);

static TSParser *parser;
static TSQuery *query;
static TSQueryCursor *cursor;
static TSTree *tree;
static char *text;
static uint32_t text_length;
// start, end, capture: three numbers a capture.
static uint32_t *spans;
static uint32_t spans_count, spans_capacity;

// Memory for the host to write a text or a query into.
EXPORT(buffer) char *buffer(uint32_t length) { return malloc(length ? length : 1); }

EXPORT(release) void release(char *pointer) { free(pointer); }

// 0: ready; otherwise the offset of the error in the query plus one.
EXPORT(start) uint32_t start(const char *source, uint32_t length) {
  parser = ts_parser_new();
  if (!ts_parser_set_language(parser, GRAMMAR())) return UINT32_MAX;
  uint32_t error_offset = 0;
  TSQueryError error = TSQueryErrorNone;
  query = ts_query_new(GRAMMAR(), source, length, &error_offset, &error);
  if (!query) return error_offset + 1;
  cursor = ts_query_cursor_new();
  return 0;
}

// The text after an edit of the old one; the buffer passes to the module.
EXPORT(edit) void edit(uint32_t start_byte, uint32_t old_end_byte, uint32_t new_end_byte,
                       uint32_t start_row, uint32_t start_column, uint32_t old_end_row,
                       uint32_t old_end_column, uint32_t new_end_row, uint32_t new_end_column) {
  if (!tree) return;
  TSInputEdit input_edit = {
    start_byte, old_end_byte, new_end_byte,
    {start_row, start_column}, {old_end_row, old_end_column}, {new_end_row, new_end_column},
  };
  ts_tree_edit(tree, &input_edit);
}

// Parses `new_text` (a buffer of the module, which keeps it) with the edited old tree. 1: a tree.
EXPORT(parse) uint32_t parse(char *new_text, uint32_t length) {
  TSTree *parsed = ts_parser_parse_string(parser, tree, new_text, length);
  if (!parsed) return 0;
  if (tree) ts_tree_delete(tree);
  if (text) free(text);
  tree = parsed;
  text = new_text;
  text_length = length;
  return 1;
}

// The captures of the highlight query in [from, to): the number of spans; `spans` gives where they are.
EXPORT(highlight) uint32_t highlight(uint32_t from, uint32_t to) {
  spans_count = 0;
  if (!tree) return 0;
  ts_query_cursor_set_byte_range(cursor, from, to);
  ts_query_cursor_exec(cursor, query, ts_tree_root_node(tree));
  TSQueryMatch match;
  uint32_t index;
  while (ts_query_cursor_next_capture(cursor, &match, &index)) {
    TSQueryCapture capture = match.captures[index];
    if (spans_count + 3 > spans_capacity) {
      spans_capacity = spans_capacity ? spans_capacity * 2 : 3 * 1024;
      spans = realloc(spans, spans_capacity * sizeof(uint32_t));
    }
    spans[spans_count++] = ts_node_start_byte(capture.node);
    spans[spans_count++] = ts_node_end_byte(capture.node);
    spans[spans_count++] = capture.index;
  }
  return spans_count / 3;
}

EXPORT(spans) uint32_t *get_spans(void) { return spans; }

EXPORT(capture_count) uint32_t capture_count(void) { return ts_query_capture_count(query); }

// The name of a capture; its length at *length.
EXPORT(capture_name) const char *capture_name(uint32_t id, uint32_t *length) {
  return ts_query_capture_name_for_id(query, id, length);
}

EXPORT(node_count) uint32_t node_count(void) {
  if (!tree) return 0;
  TSTreeCursor walk = ts_tree_cursor_new(ts_tree_root_node(tree));
  uint32_t count = 0;
  for (;;) {
    count++;
    if (ts_tree_cursor_goto_first_child(&walk)) continue;
    while (!ts_tree_cursor_goto_next_sibling(&walk)) {
      if (!ts_tree_cursor_goto_parent(&walk)) {
        ts_tree_cursor_delete(&walk);
        return count;
      }
    }
  }
}
