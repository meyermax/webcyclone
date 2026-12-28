//! The short names of the settings of the program (UI-117), as the reference has them. A setting without one is named by
//! its description, which is all the contract of the plugins has.

use std::borrow::Cow;

use rust_i18n::t;

/// The short name of a setting.
pub fn name_of(key: &str) -> Option<Cow<'static, str>> {
    Some(match key {
        "ui.theme" => t!("settings_names.ui_theme"),
        "ui.zoom" => t!("settings_names.ui_zoom"),
        "ui.font-family" => t!("settings_names.ui_font_family"),
        "ui.project-gradient" => t!("settings_names.ui_project_gradient"),
        "ui.presentation-zoom" => t!("settings_names.ui_presentation_zoom"),
        "ui.presentation-assistant" => t!("settings_names.ui_presentation_assistant"),
        "ui.status-bar" => t!("settings_names.ui_status_bar"),
        "ui.compact-mode" => t!("settings_names.ui_compact_mode"),
        "ui.tool-window-names" => t!("settings_names.ui_tool_window_names"),
        "ui.tool-window-bars" => t!("settings_names.ui_tool_window_bars"),
        "ui.widescreen-tool-windows" => t!("settings_names.ui_widescreen_tool_windows"),
        "ui.side-by-side-left" => t!("settings_names.ui_side_by_side_left"),
        "ui.side-by-side-right" => t!("settings_names.ui_side_by_side_right"),
        "ui.size-of-each-tool-window" => t!("settings_names.ui_size_of_each_tool_window"),
        "ui.quiet-notifications" => t!("settings_names.ui_quiet_notifications"),
        "ui.system-notifications" => t!("settings_names.ui_system_notifications"),
        "ui.hidden-status-widgets" => t!("settings_names.ui_hidden_status_widgets"),
        "ui.status-widgets-order" => t!("settings_names.ui_status_widgets_order"),
        "ui.navigation-bar" => t!("settings_names.ui_navigation_bar"),
        "ui.keymap" => t!("settings_names.ui_keymap"),
        "ui.abbreviations" => t!("settings_names.ui_abbreviations"),
        "ui.background-picture" => t!("settings_names.ui_background_picture"),
        "ui.background-strength" => t!("settings_names.ui_background_strength"),
        "ui.power-save" => t!("settings_names.ui_power_save"),
        "ui.date-format" => t!("settings_names.ui_date_format"),
        "ui.toolbar" => t!("settings_names.ui_toolbar"),
        "ui.toolbar-items" => t!("settings_names.ui_toolbar_items"),
        "ui.added-menu-items" => t!("settings_names.ui_added_menu_items"),
        "ui.hidden-menu-items" => t!("settings_names.ui_hidden_menu_items"),
        "ui.quick-lists" => t!("settings_names.ui_quick_lists"),
        "ui.double-tap-interval" => t!("settings_names.ui_double_tap_interval"),
        "ui.recent-files-first" => t!("settings_names.ui_recent_files_first"),
        "ui.search-everywhere-preview" => t!("settings_names.ui_search_everywhere_preview"),
        "ui.text-in-search-everywhere" => t!("settings_names.ui_text_in_search_everywhere"),
        "ui.git-in-search-everywhere" => t!("settings_names.ui_git_in_search_everywhere"),
        "debugger.show-window-at-stop" => t!("settings_names.debugger_show_window_at_stop"),
        "debugger.hide-window-at-end" => t!("settings_names.debugger_hide_window_at_end"),
        "debugger.click-removes-breakpoint" => {
            t!("settings_names.debugger_click_removes_breakpoint")
        }
        "debugger.skipped-files" => t!("settings_names.debugger_skipped_files"),
        "debugger.show-values-inline" => t!("settings_names.debugger_show_values_inline"),
        "debugger.values-under-the-pointer" => {
            t!("settings_names.debugger_values_under_the_pointer")
        }
        "debugger.sort-values" => t!("settings_names.debugger_sort_values"),
        "debugger.stop-on-errors" => t!("settings_names.debugger_stop_on_errors"),
        "debugger.stop-on-errors-named" => t!("settings_names.debugger_stop_on_errors_named"),
        "debugger.stop-on-errors-if" => t!("settings_names.debugger_stop_on_errors_if"),
        "todo.patterns" => t!("settings_names.todo_patterns"),
        "todo.continued-lines" => t!("settings_names.todo_continued_lines"),
        "todo.filters" => t!("settings_names.todo_filters"),
        "app.control-api" => t!("settings_names.app_control_api"),
        "app.open-projects-in" => t!("settings_names.app_open_projects_in"),
        "app.projects-directory" => t!("settings_names.app_projects_directory"),
        "app.confirm-quit" => t!("settings_names.app_confirm_quit"),
        "app.stop-programs-at-close" => t!("settings_names.app_stop_programs_at_close"),
        "app.reopen-projects" => t!("settings_names.app_reopen_projects"),
        "app.tabs-of-branches" => t!("settings_names.app_tabs_of_branches"),
        "plugins.port-threshold" => t!("settings_names.plugins_port_threshold"),
        "agent.claude-path" => t!("settings_names.agent_claude_path"),
        "agent.claude-arguments" => t!("settings_names.agent_claude_arguments"),
        "git.path" => t!("settings_names.git_path"),
        "git.changes-open" => t!("settings_names.git_changes_open"),
        "git.subject-limit" => t!("settings_names.git_subject_limit"),
        "git.body-limit" => t!("settings_names.git_body_limit"),
        "git.task-pattern" => t!("settings_names.git_task_pattern"),
        "git.task-prefix" => t!("settings_names.git_task_prefix"),
        "git.commit-message-request" => t!("settings_names.git_commit_message_request"),
        "git.warn-crlf" => t!("settings_names.git_warn_crlf"),
        "git.warn-no-branch" => t!("settings_names.git_warn_no_branch"),
        "git.warn-names" => t!("settings_names.git_warn_names"),
        "git.warn-large-files" => t!("settings_names.git_warn_large_files"),
        "git.task-query" => t!("settings_names.git_task_query"),
        "git.task-branch" => t!("settings_names.git_task_branch"),
        "git.task-message" => t!("settings_names.git_task_message"),
        "git.new-files" => t!("settings_names.git_new_files"),
        "git.new-files-from-outside" => t!("settings_names.git_new_files_from_outside"),
        "git.deleted-files" => t!("settings_names.git_deleted_files"),
        "git.push-window-after-commit" => t!("settings_names.git_push_window_after_commit"),
        "git.push-window-only-for-protected" => {
            t!("settings_names.git_push_window_only_for_protected")
        }
        "git.protected-branches" => t!("settings_names.git_protected_branches"),
        "git.push-rejected-update" => t!("settings_names.git_push_rejected_update"),
        "git.update-method" => t!("settings_names.git_update_method"),
        "git.fetch-every" => t!("settings_names.git_fetch_every"),
        "git.fetch-tags" => t!("settings_names.git_fetch_tags"),
        "git.push-tags" => t!("settings_names.git_push_tags"),
        "git.worktree-setup" => t!("settings_names.git_worktree_setup"),
        "git.repositories-inside" => t!("settings_names.git_repositories_inside"),
        "editor.highlight-changes" => t!("settings_names.editor_highlight_changes"),
        "editor.highlight-whitespace-changes" => {
            t!("settings_names.editor_highlight_whitespace_changes")
        }
        "editor.blame-revision" => t!("settings_names.editor_blame_revision"),
        "editor.blame-date" => t!("settings_names.editor_blame_date"),
        "editor.blame-author" => t!("settings_names.editor_blame_author"),
        "editor.blame-colors" => t!("settings_names.editor_blame_colors"),
        "git.blame-ignore-whitespace" => t!("settings_names.git_blame_ignore_whitespace"),
        "git.blame-movements" => t!("settings_names.git_blame_movements"),
        "git.blame-commit-date" => t!("settings_names.git_blame_commit_date"),
        "git.merge-takes-changes" => t!("settings_names.git_merge_takes_changes"),
        "git.merge-resolves-imports" => t!("settings_names.git_merge_resolves_imports"),
        "git.diff-ignore" => t!("settings_names.git_diff_ignore"),
        "git.diff-highlighting" => t!("settings_names.git_diff_highlighting"),
        "git.diff-context-lines" => t!("settings_names.git_diff_context_lines"),
        "git.diff-soft-wraps" => t!("settings_names.git_diff_soft_wraps"),
        "git.diff-whitespace" => t!("settings_names.git_diff_whitespace"),
        "git.diff-line-numbers" => t!("settings_names.git_diff_line_numbers"),
        "git.diff-next-file-after-last" => t!("settings_names.git_diff_next_file_after_last"),
        "git.cherry-pick-suffix" => t!("settings_names.git_cherry_pick_suffix"),
        "git.cherry-pick-empty" => t!("settings_names.git_cherry_pick_empty"),
        "git.issue-links" => t!("settings_names.git_issue_links"),
        "git.log-branch-click" => t!("settings_names.git_log_branch_click"),
        "lsp.typescript-server" => t!("settings_names.lsp_typescript_server"),
        "lsp.typescript-server-python" => t!("settings_names.lsp_typescript_server_python"),
        "lsp.node" => t!("settings_names.lsp_node"),
        "lsp.eslint" => t!("settings_names.lsp_eslint"),
        "lsp.eslint-package" => t!("settings_names.lsp_eslint_package"),
        "lsp.eslint-config" => t!("settings_names.lsp_eslint_config"),
        "lsp.eslint-files" => t!("settings_names.lsp_eslint_files"),
        "lsp.eslint-severity" => t!("settings_names.lsp_eslint_severity"),
        "lsp.old-linters" => t!("settings_names.lsp_old_linters"),
        "lsp.stylelint" => t!("settings_names.lsp_stylelint"),
        "lsp.stylelint-package" => t!("settings_names.lsp_stylelint_package"),
        "lsp.stylelint-config" => t!("settings_names.lsp_stylelint_config"),
        "lsp.stylelint-files" => t!("settings_names.lsp_stylelint_files"),
        "lsp.prettier" => t!("settings_names.lsp_prettier"),
        "lsp.prettier-package" => t!("settings_names.lsp_prettier_package"),
        "lsp.prettier-files" => t!("settings_names.lsp_prettier_files"),
        "lsp.import-paths" => t!("settings_names.lsp_import_paths"),
        "lsp.import-endings" => t!("settings_names.lsp_import_endings"),
        "lsp.import-types" => t!("settings_names.lsp_import_types"),
        "lsp.import-not-from" => t!("settings_names.lsp_import_not_from"),
        "lsp.import-order" => t!("settings_names.lsp_import_order"),
        "lsp.import-type-order" => t!("settings_names.lsp_import_type_order"),
        "lsp.quotes" => t!("settings_names.lsp_quotes"),
        "lsp.semicolons" => t!("settings_names.lsp_semicolons"),
        "biome.run" => t!("settings_names.biome_run"),
        "oxlint.run" => t!("settings_names.oxlint_run"),
        "terminal.shell-path" => t!("settings_names.terminal_shell_path"),
        "terminal.shell-arguments" => t!("settings_names.terminal_shell_arguments"),
        "terminal.font-family" => t!("settings_names.terminal_font_family"),
        "terminal.font-size" => t!("settings_names.terminal_font_size"),
        "terminal.option-as-meta" => t!("settings_names.terminal_option_as_meta"),
        "terminal.programs-write-the-clipboard" => {
            t!("settings_names.terminal_programs_write_the_clipboard")
        }
        "editor.autosave" => t!("settings_names.editor_autosave"),
        "editor.autosave-on-switch" => t!("settings_names.editor_autosave_on_switch"),
        "editor.autosave-after" => t!("settings_names.editor_autosave_after"),
        "editor.color-scheme" => t!("settings_names.editor_color_scheme"),
        "editor.font-family" => t!("settings_names.editor_font_family"),
        "editor.font-size" => t!("settings_names.editor_font_size"),
        "editor.line-spacing" => t!("settings_names.editor_line_spacing"),
        "editor.ligatures" => t!("settings_names.editor_ligatures"),
        "editor.wheel-changes-font-size" => t!("settings_names.editor_wheel_changes_font_size"),
        "editor.copy-line-without-selection" => {
            t!("settings_names.editor_copy_line_without_selection")
        }
        "editor.select-copied-line" => t!("settings_names.editor_select_copied_line"),
        "editor.paste-copied-line" => t!("settings_names.editor_paste_copied_line"),
        "editor.kept-copies" => t!("settings_names.editor_kept_copies"),
        "editor.soft-wrap" => t!("settings_names.editor_soft_wrap"),
        "editor.soft-wrap-files" => t!("settings_names.editor_soft_wrap_files"),
        "editor.file-encodings" => t!("settings_names.editor_file_encodings"),
        "editor.other-encoding" => t!("settings_names.editor_other_encoding"),
        "editor.soft-wrap-indent" => t!("settings_names.editor_soft_wrap_indent"),
        "editor.soft-wrap-longer-than" => t!("settings_names.editor_soft_wrap_longer_than"),
        "editor.line-numbers" => t!("settings_names.editor_line_numbers"),
        "editor.method-separators" => t!("settings_names.editor_method_separators"),
        "editor.indent-guides" => t!("settings_names.editor_indent_guides"),
        "editor.show-visual-guides" => t!("settings_names.editor_show_visual_guides"),
        "editor.code-lens" => t!("settings_names.editor_code_lens"),
        "editor.show-whitespaces" => t!("settings_names.editor_show_whitespaces"),
        "editor.whitespaces-leading" => t!("settings_names.editor_whitespaces_leading"),
        "editor.whitespaces-inner" => t!("settings_names.editor_whitespaces_inner"),
        "editor.whitespaces-trailing" => t!("settings_names.editor_whitespaces_trailing"),
        "editor.whitespaces-selected" => t!("settings_names.editor_whitespaces_selected"),
        "editor.import-hints" => t!("settings_names.editor_import_hints"),
        "editor.unambiguous-imports-on-the-fly" => {
            t!("settings_names.editor_unambiguous_imports_on_the_fly")
        }
        "editor.imports-on-paste" => t!("settings_names.editor_imports_on_paste"),
        "editor.breadcrumbs" => t!("settings_names.editor_breadcrumbs"),
        "editor.breadcrumbs-except" => t!("settings_names.editor_breadcrumbs_except"),
        "editor.complete-while-typing" => t!("settings_names.editor_complete_while_typing"),
        "editor.completion-sort-by-name" => t!("settings_names.editor_completion_sort_by_name"),
        "editor.complete-by-characters" => t!("settings_names.editor_complete_by_characters"),
        "editor.completion-documentation" => t!("settings_names.editor_completion_documentation"),
        "editor.completion-method-bodies" => t!("settings_names.editor_completion_method_bodies"),
        "editor.parameter-info-while-typing" => {
            t!("settings_names.editor_parameter_info_while_typing")
        }
        "editor.parameter-info-delay" => t!("settings_names.editor_parameter_info_delay"),
        "editor.parameter-info-full" => t!("settings_names.editor_parameter_info_full"),
        "editor.folding-arrows" => t!("settings_names.editor_folding_arrows"),
        "editor.folding-bottom-arrows" => t!("settings_names.editor_folding_bottom_arrows"),
        "editor.fold-file-header" => t!("settings_names.editor_fold_file_header"),
        "editor.fold-imports" => t!("settings_names.editor_fold_imports"),
        "editor.fold-documentation" => t!("settings_names.editor_fold_documentation"),
        "editor.fold-method-bodies" => t!("settings_names.editor_fold_method_bodies"),
        "editor.fold-custom-regions" => t!("settings_names.editor_fold_custom_regions"),
        "editor.tabs-placement" => t!("settings_names.editor_tabs_placement"),
        "editor.tabs-layout" => t!("settings_names.editor_tabs_layout"),
        "editor.tabs-pinned-row" => t!("settings_names.editor_tabs_pinned_row"),
        "editor.tabs-icons" => t!("settings_names.editor_tabs_icons"),
        "editor.tabs-extensions" => t!("settings_names.editor_tabs_extensions"),
        "editor.tabs-mark-modified" => t!("settings_names.editor_tabs_mark_modified"),
        "editor.tabs-close-button" => t!("settings_names.editor_tabs_close_button"),
        "editor.tabs-sort-alphabetically" => t!("settings_names.editor_tabs_sort_alphabetically"),
        "editor.tabs-open-at-the-end" => t!("settings_names.editor_tabs_open_at_the_end"),
        "editor.tabs-preview" => t!("settings_names.editor_tabs_preview"),
        "editor.splits-go-to-open-tab" => t!("settings_names.editor_splits_go_to_open_tab"),
        "editor.splits-even" => t!("settings_names.editor_splits_even"),
        "editor.tabs-double-click-hides-tool-windows" => {
            t!("settings_names.editor_tabs_double_click_hides_tool_windows")
        }
        "editor.tabs-limit" => t!("settings_names.editor_tabs_limit"),
        "editor.tabs-after-closing" => t!("settings_names.editor_tabs_after_closing"),
        "editor.inheritance-marks" => t!("settings_names.editor_inheritance_marks"),
        "editor.gutter-implemented" => t!("settings_names.editor_gutter_implemented"),
        "editor.gutter-implements" => t!("settings_names.editor_gutter_implements"),
        "editor.gutter-overridden" => t!("settings_names.editor_gutter_overridden"),
        "editor.gutter-overrides" => t!("settings_names.editor_gutter_overrides"),
        "editor.postfix-completion" => t!("settings_names.editor_postfix_completion"),
        "editor.postfix-key" => t!("settings_names.editor_postfix_key"),
        "editor.pair-brackets" => t!("settings_names.editor_pair_brackets"),
        "editor.pair-quotes" => t!("settings_names.editor_pair_quotes"),
        "editor.surround-selection" => t!("settings_names.editor_surround_selection"),
        "editor.tab-leaves-brackets" => t!("settings_names.editor_tab_leaves_brackets"),
        "editor.camel-humps" => t!("settings_names.editor_camel_humps"),
        "editor.align-on-typing" => t!("settings_names.editor_align_on_typing"),
        "editor.reformat-on-paste" => t!("settings_names.editor_reformat_on_paste"),
        "editor.comment-continues" => t!("settings_names.editor_comment_continues"),
        "editor.comment-moves-caret" => t!("settings_names.editor_comment_moves_caret"),
        "editor.paste-continues-comment" => t!("settings_names.editor_paste_continues_comment"),
        "editor.string-becomes-template" => t!("settings_names.editor_string_becomes_template"),
        "editor.dollar-surrounds-selection" => {
            t!("settings_names.editor_dollar_surrounds_selection")
        }
        "editor.paste-escapes-in-strings" => t!("settings_names.editor_paste_escapes_in_strings"),
        "editor.paste-html-as-jsx" => t!("settings_names.editor_paste_html_as_jsx"),
        "editor.close-tags" => t!("settings_names.editor_close_tags"),
        "editor.quote-attributes" => t!("settings_names.editor_quote_attributes"),
        "editor.rename-paired-tags" => t!("settings_names.editor_rename_paired_tags"),
        "editor.sticky-lines" => t!("settings_names.editor_sticky_lines"),
        "editor.sticky-lines-limit" => t!("settings_names.editor_sticky_lines_limit"),
        "editor.sticky-lines-except" => t!("settings_names.editor_sticky_lines_except"),
        "editor.highlight-current-scope" => t!("settings_names.editor_highlight_current_scope"),
        "editor.highlight-usages" => t!("settings_names.editor_highlight_usages"),
        "editor.highlight-selected-text" => t!("settings_names.editor_highlight_selected_text"),
        "editor.documentation-on-mouse-move" => {
            t!("settings_names.editor_documentation_on_mouse_move")
        }
        "editor.documentation-delay" => t!("settings_names.editor_documentation_delay"),
        "editor.package-versions" => t!("settings_names.editor_package_versions"),
        "editor.documentation-toolbar" => t!("settings_names.editor_documentation_toolbar"),
        "editor.documentation-font-size" => t!("settings_names.editor_documentation_font_size"),
        "editor.next-problem" => t!("settings_names.editor_next_problem"),
        "editor.compact-problems-widget" => t!("settings_names.editor_compact_problems_widget"),
        "editor.markdown-layout" => t!("settings_names.editor_markdown_layout"),
        "editor.markdown-below" => t!("settings_names.editor_markdown_below"),
        "editor.markdown-scroll-together" => {
            t!("settings_names.editor_markdown_scroll_together")
        }
        "shell.check" => t!("settings_names.shell_check"),
        "shell.shellcheck-path" => t!("settings_names.shell_shellcheck_path"),
        "shell.shfmt-path" => t!("settings_names.shell_shfmt_path"),
        "editor.markdown-size" => t!("settings_names.editor_markdown_size"),
        "editor.markdown-lists" => t!("settings_names.editor_markdown_lists"),
        "editor.markdown-tables" => t!("settings_names.editor_markdown_tables"),
        "editor.markdown-toolbar" => t!("settings_names.editor_markdown_toolbar"),
        "editor.indent-size" => t!("settings_names.editor_indent_size"),
        "editor.generate-override-keyword" => {
            t!("settings_names.editor_generate_override_keyword")
        }
        "editor.override-calls-parent" => t!("settings_names.editor_override_calls_parent"),
        "editor.indent-with-tabs" => t!("settings_names.editor_indent_with_tabs"),
        "editor.detect-indents" => t!("settings_names.editor_detect_indents"),
        "editor.editorconfig" => t!("settings_names.editor_editorconfig"),
        "editor.hard-wrap-at" => t!("settings_names.editor_hard_wrap_at"),
        "editor.visual-guides" => t!("settings_names.editor_visual_guides"),
        "editor.file-types" => t!("settings_names.editor_file_types"),
        "editor.files-of-plugins" => t!("settings_names.editor_files_of_plugins"),
        "editor.typescript-answers" => t!("settings_names.editor_typescript_answers"),
        "editor.colors-by-meaning" => t!("settings_names.editor_colors_by_meaning"),
        "editor.color-of-each-variable" => t!("settings_names.editor_color_of_each_variable"),
        "editor.intention-bulb" => t!("settings_names.editor_intention_bulb"),
        "editor.intention-preview" => t!("settings_names.editor_intention_preview"),
        "editor.spelling" => t!("settings_names.editor_spelling"),
        "editor.spelling-words" => t!("settings_names.editor_spelling_words"),
        "editor.spelling-project-words" => t!("settings_names.editor_spelling_project_words"),
        "editor.spelling-dictionaries" => t!("settings_names.editor_spelling_dictionaries"),
        "editor.grammar" => t!("settings_names.editor_grammar"),
        "editor.language-injections" => t!("settings_names.editor_language_injections"),
        "editor.inlay-hints" => t!("settings_names.editor_inlay_hints"),
        "editor.inlay-hints-parameters" => t!("settings_names.editor_inlay_hints_parameters"),
        "editor.inlay-hints-every-parameter" => {
            t!("settings_names.editor_inlay_hints_every_parameter")
        }
        "editor.inlay-hints-types" => t!("settings_names.editor_inlay_hints_types"),
        "editor.inlay-hints-values" => t!("settings_names.editor_inlay_hints_values"),
        "editor.inlay-hints-except" => t!("settings_names.editor_inlay_hints_except"),
        "editor.code-vision" => t!("settings_names.editor_code_vision"),
        "editor.code-vision-usages" => t!("settings_names.editor_code_vision_usages"),
        "editor.code-vision-implementations" => {
            t!("settings_names.editor_code_vision_implementations")
        }
        "editor.code-vision-author" => t!("settings_names.editor_code_vision_author"),
        "editor.inline-blame" => t!("settings_names.editor_inline_blame"),
        "editor.format-on-save" => t!("settings_names.editor_format_on_save"),
        "editor.format-on-save-scope" => t!("settings_names.editor_format_on_save_scope"),
        "editor.format-on-save-files" => t!("settings_names.editor_format_on_save_files"),
        "editor.optimize-imports-on-save" => t!("settings_names.editor_optimize_imports_on_save"),
        "editor.fix-on-save" => t!("settings_names.editor_fix_on_save"),
        "editor.strip-trailing-spaces" => t!("settings_names.editor_strip_trailing_spaces"),
        "editor.remove-trailing-blank-lines" => {
            t!("settings_names.editor_remove_trailing_blank_lines")
        }
        "editor.keep-spaces-at-caret" => t!("settings_names.editor_keep_spaces_at_caret"),
        "editor.final-newline" => t!("settings_names.editor_final_newline"),
        "editor.tree-guides" => t!("settings_names.editor_tree_guides"),
        "editor.tree-compact" => t!("settings_names.editor_tree_compact"),
        "project-tree.folders-first" => t!("settings_names.project_tree_folders_first"),
        "project-tree.sort-by-type" => t!("settings_names.project_tree_sort_by_type"),
        "project-tree.excluded-files" => t!("settings_names.project_tree_excluded_files"),
        "project-tree.open-files-on-click" => {
            t!("settings_names.project_tree_open_files_on_click")
        }
        "project-tree.open-directories-on-click" => {
            t!("settings_names.project_tree_open_directories_on_click")
        }
        "project-tree.follow-editor" => t!("settings_names.project_tree_follow_editor"),
        "project-tree.file-nesting" => t!("settings_names.project_tree_file_nesting"),
        "data-files.expand-pasted-keys" => t!("settings_names.data_files_expand_keys"),
        "data-files.smart-typing" => t!("settings_names.data_files_smart_typing"),
        "data-files.schemas" => t!("settings_names.data_files_schemas"),
        "data-files.schemas-from-the-network" => t!("settings_names.data_files_network"),
        "project-tree.ignored" => t!("settings_names.project_tree_ignored"),
        "project-tree.nesting-rules" => t!("settings_names.project_tree_nesting_rules"),
        "search.excluded" => t!("settings_names.search_excluded"),
        "editor.test-directories" => t!("settings_names.editor_test_directories"),
        "editor.resource-directories" => t!("settings_names.editor_resource_directories"),
        "editor.hierarchy-scope" => t!("settings_names.editor_hierarchy_scope"),
        "editor.hierarchy-sort-alphabetically" => {
            t!("settings_names.editor_hierarchy_sort_alphabetically")
        }
        "editor.hierarchy-autoscroll-to-source" => {
            t!("settings_names.editor_hierarchy_autoscroll_to_source")
        }
        "navigation.structure-sort-by-visibility" => {
            t!("settings_names.navigation_structure_sort_by_visibility")
        }
        "navigation.structure-sort-alphabetically" => {
            t!("settings_names.navigation_structure_sort_alphabetically")
        }
        "navigation.structure-fields" => t!("settings_names.navigation_structure_fields"),
        "navigation.structure-inherited" => t!("settings_names.navigation_structure_inherited"),
        "navigation.structure-group-inherited" => {
            t!("settings_names.navigation_structure_group_inherited")
        }
        "navigation.file-structure-inherited" => {
            t!("settings_names.navigation_file_structure_inherited")
        }
        "navigation.structure-autoscroll-to-source" => {
            t!("settings_names.navigation_structure_autoscroll_to_source")
        }
        "navigation.structure-autoscroll-from-source" => {
            t!("settings_names.navigation_structure_autoscroll_from_source")
        }
        "navigation.file-structure-sort-alphabetically" => {
            t!("settings_names.navigation_file_structure_sort_alphabetically")
        }
        "navigation.file-structure-narrow-down" => {
            t!("settings_names.navigation_file_structure_narrow_down")
        }
        _ => return None,
    })
}

/// The settings whose name says all their description does: it is not shown under the name.
const CLEAR: &[&str] = &[
    "lsp.import-types",
    "editor.autosave",
    "editor.autosave-on-switch",
    "editor.copy-line-without-selection",
    "editor.tabs-placement",
    "editor.tabs-layout",
    "editor.tabs-pinned-row",
    "editor.tabs-icons",
    "editor.tabs-extensions",
    "editor.tabs-close-button",
    "editor.tabs-sort-alphabetically",
    "editor.tabs-open-at-the-end",
    "editor.tabs-after-closing",
    "editor.pair-brackets",
    "editor.pair-quotes",
    "editor.surround-selection",
    "editor.tab-leaves-brackets",
    "editor.align-on-typing",
    "editor.comment-moves-caret",
    "editor.paste-continues-comment",
    "editor.string-becomes-template",
    "editor.dollar-surrounds-selection",
    "editor.paste-html-as-jsx",
    "editor.sticky-lines-limit",
    "editor.documentation-on-mouse-move",
    "editor.documentation-font-size",
    "editor.code-vision-usages",
    "editor.code-vision-implementations",
    "editor.code-vision-author",
    "editor.optimize-imports-on-save",
    "editor.fix-on-save",
    "editor.remove-trailing-blank-lines",
    "editor.final-newline",
    "editor.hierarchy-sort-alphabetically",
    "navigation.structure-sort-alphabetically",
    "navigation.structure-fields",
    "navigation.file-structure-sort-alphabetically",
    "project-tree.folders-first",
    "project-tree.follow-editor",
];

pub fn is_clear(key: &str) -> bool {
    CLEAR.contains(&key)
}
