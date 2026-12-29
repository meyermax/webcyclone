//! The settings of the client in the words of `tsserver`. The client says them once, as TypeScript 7 reads them
//! ([`conversation::settings`](crate::conversation)); a value that is left out keeps what it was, so nothing is left out.

use serde_json::{Value, json};

/// The section that is read: the ones of JavaScript say the same.
pub(super) const SECTION: &str = "typescript";

/// The arguments of `configure`.
pub(super) fn configure(settings: &Value) -> Value {
    let (format, preferences) = (&settings["format"], &settings["preferences"]);
    let hints = &settings["inlayHints"];
    let is_on = |hint: &str| hints[hint]["enabled"].clone();
    let order = &preferences["organizeImports"];
    json!({
        "hostInfo": "WebCyclone",
        "formatOptions": {
            "tabSize": format["tabSize"],
            "indentSize": format["indentSize"],
            "convertTabsToSpaces": format["convertTabsToSpaces"],
            "semicolons": known(&format["semicolons"]),
        },
        "preferences": {
            "includeCompletionsForModuleExports": preferences["includeCompletionsForModuleExports"],
            "includeCompletionsForImportStatements": true,
            "includeCompletionsWithInsertText": preferences["includeCompletionsWithInsertText"],
            // The place inside `name=""` of JSX.
            "includeCompletionsWithSnippetText": true,
            "includeAutomaticOptionalChainCompletions": preferences["includeAutomaticOptionalChainCompletions"],
            "useLabelDetailsInCompletionEntries": true,
            "allowIncompleteCompletions": true,
            "displayPartsForJSDoc": false,
            "jsxAttributeCompletionStyle": known(&preferences["jsxAttributeCompletionStyle"]),
            "quotePreference": known(&preferences["quoteStyle"]),
            "importModuleSpecifierPreference": known(&preferences["importModuleSpecifier"]),
            "importModuleSpecifierEnding": known(&preferences["importModuleSpecifierEnding"]),
            "preferTypeOnlyAutoImports": preferences["preferTypeOnlyAutoImports"],
            "autoImportSpecifierExcludeRegexes": preferences["autoImportSpecifierExcludeRegexes"],
            "organizeImportsIgnoreCase": match order["caseSensitivity"].as_str() {
                Some("caseInsensitive") => json!(true),
                Some("caseSensitive") => json!(false),
                _ => json!("auto"),
            },
            "organizeImportsTypeOrder": match order["typeOrder"].as_str() {
                Some(of @ ("first" | "last" | "inline")) => json!(of),
                _ => Value::Null,
            },
            "providePrefixAndSuffixTextForRename": preferences["useAliasesForRenames"],
            "allowRenameOfImportPath": false,
            "allowTextChangesInNewFiles": true,
            "excludeLibrarySymbolsInNavTo": settings["workspaceSymbols"]["excludeLibrarySymbols"],
            "includeInlayParameterNameHints": known(&is_on("parameterNames")),
            "includeInlayParameterNameHintsWhenArgumentMatchesName": false,
            "includeInlayFunctionParameterTypeHints": is_on("parameterTypes"),
            "includeInlayVariableTypeHints": is_on("variableTypes"),
            "includeInlayVariableTypeHintsWhenTypeMatchesName": false,
            "includeInlayPropertyDeclarationTypeHints": is_on("propertyDeclarationTypes"),
            "includeInlayFunctionLikeReturnTypeHints": is_on("functionLikeReturnTypes"),
            "includeInlayEnumMemberValueHints": is_on("enumMemberValues"),
        },
    })
}

/// A word of a setting; an empty one says nothing.
fn known(word: &Value) -> Value {
    let word = word.as_str().filter(|word| !word.is_empty());
    word.map_or(Value::Null, Value::from)
}

/// `compilerOptionsForInferredProjects`: for the files that no `tsconfig.json` is about. `bundler`: TypeScript 5 knows it.
pub(super) fn of_loose_files(bundler: bool) -> Value {
    json!({"options": {
        "module": "ESNext",
        "moduleResolution": if bundler { "Bundler" } else { "Node" },
        "target": "ES2022",
        "jsx": "Preserve",
        "allowJs": true,
        "allowSyntheticDefaultImports": true,
        "allowNonTsExtensions": true,
        "resolveJsonModule": true,
    }})
}
