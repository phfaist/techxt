//! The document-furniture categories: `refs`, `links`, `graphics`, `titling`,
//! `preamble` and `inputs`, plus the empty stub categories.

#![cfg(feature = "xp")]

use std::any::Any;
use std::string::String;

use techy::core::constructs::{MissingMandatoryArgument, UnresolvableSourceReference};
use techy::core::node::NodeRef;
use techy::error::{Recovery, Severity};
use techy::latexlike::InputMacroSpec;
use techy::source::SourceSpan;
use techy::source::{
    check_include_chain, MapResolver, ResolveError, ResolveErrorKind, ResolvedContent,
    SourceResolver,
};
use techy_xp::lang::LatexlikeXp;

use techxt::convert::MacroDefinitions;
use techxt::def::{DefinitionSet, TechxtMacroSpec};
use techxt::diag::InputNotResolved;
use techxt::Converter;

fn text(latex: &str) -> String {
    Converter::standard()
        .latex_to_text(latex)
        .expect("parses")
        .text
}

// ---------------------------------------------------------------------- refs

#[test]
fn references_render_as_markers() {
    assert_eq!(text(r"see \ref{sec:one}"), "see <ref>\n");
    assert_eq!(
        text(r"\autoref{x} \cref{x} \vref{x} \pageref{x}"),
        "<ref> <ref> <ref> <ref>\n"
    );
    assert_eq!(text(r"\Cref{x} says"), "<Ref> says\n");
    assert_eq!(text(r"in \eqref{eq:one}"), "in (<ref>)\n");
}

#[test]
fn citations_render_as_markers() {
    assert_eq!(text(r"\cite{a}"), "<cit.>\n");
    assert_eq!(text(r"\cite[p.~3]{a}"), "<cit.>\n");
    assert_eq!(text(r"\citet{a} and \citep{b}"), "<cit.> and <cit.>\n");
}

#[test]
fn a_label_renders_as_nothing_and_never_leaks_its_key() {
    assert_eq!(text(r"a\label{sec:one}b"), "ab\n");
    assert_eq!(text(r"a\nocite{key}b"), "ab\n");
}

// --------------------------------------------------------------------- links

#[test]
fn a_url_argument_is_verbatim() {
    // The characters that would otherwise start a macro, a subscript or a comment all
    // survive.
    assert_eq!(
        text(r"\url{https://ex.org/a_b#c%20d}"),
        "<https://ex.org/a_b#c%20d>\n"
    );
    assert_eq!(text(r"\nolinkurl{a_b}"), "<a_b>\n");
}

#[test]
fn a_link_keeps_its_url_whole_under_a_narrow_wrap() {
    let converter = Converter::builder()
        .wrap_width(Some(10))
        .build()
        .expect("builds");
    let converted = converter
        .latex_to_text(r"see \href{https://ex.org/a_b}{link}")
        .expect("parses")
        .text;
    // The URL is one unbreakable run, so it overflows rather than splitting.
    assert!(converted.contains("<https://ex.org/a_b>"), "{converted:?}");
}

// ------------------------------------------------------------------ graphics

#[test]
fn a_graphic_is_an_indented_placeholder_block() {
    assert_eq!(
        text(r"before \includegraphics[width=2cm]{fig.png} after"),
        "before\n\n    < g r a p h i c s >\n\nafter\n"
    );
    // The optional argument is optional.
    assert_eq!(
        text(r"\includegraphics{fig.png}"),
        "    < g r a p h i c s >\n"
    );
}

// ------------------------------------------------------------------- titling

#[test]
fn a_title_block_is_laid_out_under_a_rule_as_wide_as_the_widest_line() {
    assert_eq!(
        text(r"\title{On Motion}\author{A. Einstein}\date{1905}\maketitle"),
        "On Motion\n    A. Einstein\n    1905\n===============\n"
    );
}

#[test]
fn the_fields_may_be_declared_anywhere_and_print_nothing_where_they_are() {
    assert_eq!(text(r"\title{T}"), "");
    // Recorded in the run state, used by a sibling later on.
    assert_eq!(
        text(r"\title{T}Body.\author{A}\date{D}\maketitle"),
        "Body.\n\nT\n    A\n    D\n=====\n"
    );
}

#[test]
fn missing_fields_say_so_in_the_output() {
    assert_eq!(
        text(r"\maketitle"),
        "<no title>\n    <no author>\n    <today>\n===============\n"
    );
    assert_eq!(
        text(r"\title{T}\maketitle"),
        "T\n    <no author>\n    <today>\n===============\n"
    );
}

#[test]
fn today_comes_from_the_options_or_says_it_does_not_know() {
    assert_eq!(text(r"\today"), "<today>\n");
    let converter = Converter::builder()
        .today(Some("1 April 1905".into()))
        .build()
        .expect("builds");
    assert_eq!(
        converter.latex_to_text(r"\today").expect("parses").text,
        "1 April 1905\n"
    );
    // …and `\maketitle` falls back to the same resolution for a missing date.
    assert_eq!(
        converter
            .latex_to_text(r"\title{T}\author{A}\maketitle")
            .expect("parses")
            .text,
        "T\n    A\n    1 April 1905\n================\n"
    );
}

#[test]
fn the_title_block_measures_display_columns() {
    // The rule is as wide as the widest line, counted in columns rather than bytes.
    assert_eq!(
        text(r"\title{漢字}\author{A}\date{D}\maketitle"),
        "漢字\n    A\n    D\n=====\n"
    );
}

// ------------------------------------------------------------------ preamble

#[test]
fn preamble_declarations_consume_their_arguments_and_say_nothing() {
    // The defining commands are honoured (see `tests/defs_macros.rs` for what that
    // means), but *contributing nothing to the text* is unchanged: a definition renders
    // as nothing whether it defined something or was merely consumed. Both converters
    // are checked, because the property belongs to both.
    for converter in [Converter::standard(), declared_only()] {
        for latex in [
            r"\documentclass[12pt,a4paper]{article}",
            r"\usepackage[utf8]{inputenc}",
            r"\RequirePackage{amsmath}",
            r"\newcommand*{\foo}[2][d]{body}",
            r"\renewcommand{\foo}{body}",
            r"\providecommand{\foo}{body}",
            r"\def\foo{body}",
            r"\newenvironment{env}[1][d]{begin}{end}",
            r"\renewenvironment{env}{begin}{end}",
            r"\newtheorem{thm}[counter]{Theorem}[section]",
            r"\setlength{\parindent}{0pt}",
            r"\addtolength{\parskip}{1ex}",
            r"\setcounter{page}{1}",
            r"\addtocounter{page}{1}",
            r"\pagestyle{empty}",
            r"\thispagestyle{plain}",
            r"\hypersetup{colorlinks=true}",
            r"\graphicspath{{figures/}}",
            r"\bibliographystyle{plain}",
            r"\bibliography{refs}",
        ] {
            let conversion = converter.latex_to_text(latex).expect("parses");
            assert_eq!(conversion.text, "", "{latex:?} left text behind");
            // Known constructs: rendering them as nothing is the complete answer, so
            // nothing is reported.
            assert!(
                conversion.diagnostics.is_empty(),
                "{latex:?} reported {:?}",
                conversion
                    .diagnostics
                    .iter()
                    .map(|d| d.identifier())
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn a_preamble_declaration_does_not_swallow_what_follows_it() {
    assert_eq!(
        text("\\documentclass{article}\n\\usepackage{amsmath}\n\nBody text."),
        "Body text.\n"
    );
}

// -------------------------------------------------------------------- inputs

#[test]
fn an_unresolved_include_is_a_note_and_not_an_error() {
    // No attached slot means "not resolved", which is an ordinary configuration and not
    // a failure of anything.
    let conversion = Converter::standard()
        .latex_to_text(r"a\input{chapters/intro.tex}b")
        .expect("parses");
    assert_eq!(conversion.text, "ab\n");
    assert!(!conversion.diagnostics.has_errors());

    let notes: Vec<&InputNotResolved> = conversion.diagnostics.conditions().collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].target, "chapters/intro.tex");

    let included = Converter::standard()
        .latex_to_text(r"\include{part2}")
        .expect("parses");
    assert_eq!(
        included
            .diagnostics
            .conditions::<InputNotResolved>()
            .count(),
        1
    );
}

/// A resolver that answers from a map and refuses an include cycle, which is the
/// division of labour techy prescribes: recursion policy is the embedder's.
#[derive(Debug)]
struct Files {
    map: MapResolver,
}

impl Files {
    fn new(entries: &[(&str, &str)]) -> Files {
        let mut map = MapResolver::new();
        for (reference, content) in entries {
            map.insert(*reference, *content);
        }
        Files {
            // The cycle check compares origins, so each resolved source must carry its
            // reference as its origin.
            map: map.with_reference_as_origin(),
        }
    }
}

impl SourceResolver for Files {
    fn resolve(
        &self,
        reference: &str,
        triggered_at: &SourceSpan,
    ) -> Result<ResolvedContent, ResolveError> {
        check_include_chain(
            reference,
            &String::from(reference),
            triggered_at,
            |origin: &Option<String>| origin.clone(),
            Some(8),
        )?;
        SourceResolver::<Option<String>>::resolve(&self.map, reference, triggered_at)
    }
}

fn including(entries: &[(&str, &str)]) -> Converter {
    Converter::builder()
        .source_resolver(Files::new(entries))
        .build()
        .expect("builds")
}

#[test]
fn an_input_pulls_in_the_resolved_content() {
    // `ConverterBuilder::source_resolver` reaches the `\input` definition, which is
    // what makes inclusion work at all.
    let converter = including(&[
        ("intro.tex", "the beginning"),
        ("both.tex", r"one \input{intro.tex} two"),
    ]);
    let conversion = converter
        .latex_to_text(r"a \input{intro.tex} b")
        .expect("parses");
    assert_eq!(conversion.text, "a the beginning b\n");
    assert!(
        conversion.diagnostics.is_empty(),
        "{:?}",
        conversion.diagnostics
    );

    // Nested inclusion composes, and `\include` is registered the same way.
    assert_eq!(
        converter
            .latex_to_text(r"\include{both.tex}")
            .expect("parses")
            .text,
        "one the beginning two\n"
    );
}

/// The reference is a `BracedOnly` group, not a chars-group, so techy-xp expands what
/// is written inside the braces (`defs/inputs.rs`, *The reference is a group*).
#[test]
fn a_macro_in_the_reference_expands() {
    let conversion = including(&[("chapter.tex", "included")])
        .latex_to_text(r"\newcommand\name{chapter.tex}a \input{\name} b")
        .expect("parses");
    assert_eq!(conversion.text, "a included b\n");
    assert!(
        conversion.diagnostics.is_empty(),
        "{:?}",
        conversion.diagnostics
    );
}

/// `BracedOnly` again, for the half that is *not* about expansion: no single-token
/// fallback, so an unbraced reference is a missing argument rather than an inclusion of
/// the file `c` with `hapter.tex` left in the document.
#[test]
fn an_unbraced_reference_is_a_missing_argument() {
    let conversion = including(&[("chapter.tex", "included")])
        .latex_to_text(r"a \input chapter.tex b")
        .expect("parses");
    assert_eq!(conversion.text, "a chapter.tex b\n");
    assert_eq!(
        conversion
            .diagnostics
            .conditions::<MissingMandatoryArgument>()
            .count(),
        1,
        "{:?}",
        conversion.diagnostics
    );
}

/// A character that is a specials elsewhere is ordinary text here, so a file name keeps
/// it — the case techy's chars-group exists for, which techxt has without one.
#[test]
fn an_underscore_in_the_reference_reads_as_written() {
    let conversion = including(&[("my_file.tex", "underscored")])
        .latex_to_text(r"a \input{my_file.tex} b")
        .expect("parses");
    assert_eq!(conversion.text, "a underscored b\n");
    assert!(
        conversion.diagnostics.is_empty(),
        "{:?}",
        conversion.diagnostics
    );
}

#[test]
fn the_include_cycle_guard_still_fires() {
    // The resolver's own policy (techy's `check_include_chain`) is what refuses the
    // cycle; techxt must not swallow the resulting diagnostic.
    let converter = including(&[("a.tex", r"x\input{a.tex}y")]);
    let conversion = converter.latex_to_text(r"\input{a.tex}").expect("parses");

    // The outer inclusion succeeded; the inner one was refused and rendered nothing.
    assert_eq!(conversion.text, "xy\n");
    let refusals: Vec<&UnresolvableSourceReference> = conversion.diagnostics.conditions().collect();
    assert_eq!(refusals.len(), 1, "{:?}", conversion.diagnostics);
    assert_eq!(refusals[0].reference, "a.tex");
    assert_eq!(refusals[0].error.kind(), ResolveErrorKind::IncludeCycle);
}

#[test]
fn an_include_the_resolver_cannot_answer_stays_a_note() {
    // With a resolver in place, no attached slot is `Err(UnknownSlotName)`, which the
    // handler reads as "not resolved" and reports as a note. techxt itself raises no
    // error either way.
    let conversion = including(&[("known.tex", "here")])
        .latex_to_text(r"\input{missing.tex}")
        .expect("parses");
    assert_eq!(conversion.text, "");
    let notes: Vec<&InputNotResolved> = conversion.diagnostics.conditions().collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].target, "missing.tex");
    assert_eq!(
        conversion
            .diagnostics
            .iter()
            .filter(|d| {
                d.identifier().starts_with("techxt.") && d.severity() == Severity::Error
            })
            .count(),
        0
    );
}

#[test]
fn a_converter_without_a_resolver_does_not_even_try_to_resolve() {
    // Registering techy's inclusion spec unconditionally would diagnose every `\input`
    // in a resolver-less converter — and refuse to parse at all under strict recovery.
    // The definitions therefore register it only when there is something to resolve.
    let strict = Converter::builder()
        .recovery(Recovery::Strict)
        .build()
        .expect("builds");
    let conversion = strict
        .latex_to_text(r"a\input{chapter.tex}b")
        .expect("parses");
    assert_eq!(conversion.text, "ab\n");
    assert!(!conversion.diagnostics.has_errors());
    assert_eq!(
        conversion
            .diagnostics
            .conditions::<InputNotResolved>()
            .count(),
        1
    );
}

#[test]
fn the_foreign_input_spec_resolves_its_rule_at_dispatch_step_3() {
    // techy's inclusion spec is not a `TechxtMacroSpec`, so the rule cannot ride inside
    // it and step 2's downcast misses. The rule is found at step 3, in the name-keyed
    // fallback table — which the rendered output above proves, and this test pins the
    // mechanism so that a future "why is this spec not ours?" does not get answered by
    // breaking it.
    let converter = including(&[("intro.tex", "included")]);
    let parsed = converter
        .language()
        .parse(r"\input{intro.tex}")
        .expect("parses");
    let node: NodeRef<'_, LatexlikeXp> = parsed.tree.root().child(0).expect("the invocation");
    let spec = node.spec().expect("a spec");
    let object = &**spec as &dyn Any;
    assert!(
        object.downcast_ref::<TechxtMacroSpec>().is_none(),
        "step 2 must miss: the spec is techy's, not techxt's"
    );
    assert!(
        object
            .downcast_ref::<InputMacroSpec<LatexlikeXp>>()
            .is_some(),
        "the registered spec is techy's inclusion spec"
    );
    // And the rule was still found, by name.
    assert_eq!(converter.tree_to_text(&parsed.tree).text, "included\n");
}

// --------------------------------------------------------------------- stubs

#[test]
fn every_stub_category_is_present_and_empty() {
    // The category list is fixed; the ones still to be filled are nonetheless part of
    // `standard()` so that the order cannot drift while they are written.
    let empty = |category: techxt::def::Category| {
        let converter = Converter::builder()
            .definitions(DefinitionSet::new().with(category))
            .build()
            .expect("an empty category builds");
        // Nothing is defined, so every command is unknown and renders as nothing.
        assert_eq!(
            converter
                .latex_to_text(r"a \anything b")
                .expect("parses")
                .text,
            "a b\n"
        );
    };
    empty(techxt::defs::mathcore::category());
    empty(techxt::defs::mathenvs::category());
    empty(techxt::defs::subsuperscripts::category());
    empty(techxt::defs::lists::category());
    empty(techxt::defs::verbatim::category());
    empty(techxt::defs::tables::category());
    empty(techxt::defs::theorems::category());
    empty(techxt::defs::symbols_extra::category());
    empty(techxt::defs::natbib::category());
}

// ------------------------------------------------------------------ document

#[test]
fn a_complete_latex_file_converts_silently() {
    // Nothing standard reaches the unknown policy out of the box. The `document`
    // environment is what makes that true of a *file* rather than of a fragment —
    // without it techy has no definition to resolve `\begin{document}` against and
    // reports an error, and every complete document is a failed conversion however
    // clean it is.
    let converted = Converter::standard()
        .latex_to_text(
            "\\documentclass[11pt]{article}\n\
             \\usepackage{amsmath}\n\
             \\begin{document}\n\
             Hello, reader.\n\
             \\end{document}\n",
        )
        .expect("parses");
    assert_eq!(converted.text, "Hello, reader.\n");
    assert!(
        converted.diagnostics.is_empty(),
        "{:?}",
        converted.diagnostics
    );
}

#[test]
fn and_separates_two_authors() {
    assert_eq!(
        text(r"\title{T}\author{A. One \and B. Two}\date{1970}\maketitle"),
        "T\n    A. One and B. Two\n    1970\n=====================\n"
    );
}

#[test]
fn the_bibliography_keeps_its_entries_apart() {
    assert_eq!(
        text(
            "\\begin{thebibliography}{9}\n\
             \\bibitem{a} A. Author, Title, 1999.\n\
             \\bibitem{b} B. Author, Other, 2001.\n\
             \\end{thebibliography}"
        ),
        "A. Author, Title, 1999.\n\nB. Author, Other, 2001.\n"
    );
}

#[test]
fn document_structure_commands_are_known_and_print_nothing() {
    let converted = Converter::standard()
        .latex_to_text(
            r"\tableofcontents\listoffigures\appendix\markboth{l}{r}\addcontentsline{toc}{section}{x}text",
        )
        .expect("parses");
    assert_eq!(converted.text, "text\n");
    assert!(
        converted.diagnostics.is_empty(),
        "{:?}",
        converted.diagnostics
    );
}

#[test]
fn the_late_preamble_declarations_swallow_their_arguments() {
    let converted = Converter::standard()
        .latex_to_text(
            r"\newlength{\gap}\settowidth{\gap}{wide}\newcounter{step}\DeclareMathOperator{\tr}{tr}text",
        )
        .expect("parses");
    assert_eq!(converted.text, "text\n");
    assert!(
        converted.diagnostics.is_empty(),
        "{:?}",
        converted.diagnostics
    );
}

/// The converter with the defining commands only declared — techxt 0.1.0's answer.
fn declared_only() -> Converter {
    Converter::builder()
        .macro_definitions(MacroDefinitions::Declared)
        .build()
        .expect("builds")
}

#[test]
fn a_definition_can_redefine_a_macro_techxt_knows() {
    // Every physics preamble does this, and parsing `{\vec}` as markup made the whole
    // document a failed conversion, because `\vec` takes an argument and there was none.
    // With the definers on, the definer reads the name without resolving it and the
    // redefinition is simply made; with them off, `{\vec}` is four characters that
    // render as nothing. Neither reaches the text, and neither reports anything — what
    // a redefinition then *does* is `tests/defs_macros.rs`'s business.
    for converter in [Converter::standard(), declared_only()] {
        let converted = converter
            .latex_to_text("\\renewcommand{\\vec}[1]{\\mathbf{#1}}\nText.")
            .expect("parses");
        assert_eq!(converted.text, "Text.\n");
        assert!(
            converted.diagnostics.is_empty(),
            "{:?}",
            converted.diagnostics
        );
    }
}

#[test]
fn an_environment_definition_may_be_unbalanced() {
    // The two halves of a `\newenvironment` are deliberately unbalanced — that is what
    // an environment definition *is* — so neither the unterminated `\begin` nor the
    // orphan `\end` may be a parse error. The definer captures each half as a macro
    // body; the off switch reads each as characters. Both are pinned, because parsing
    // either half as markup is what used to fail.
    for converter in [Converter::standard(), declared_only()] {
        let converted = converter
            .latex_to_text(
                "\\newenvironment{myenv}{\\begin{center}\\bfseries}{\\end{center}}\nText.",
            )
            .expect("parses");
        assert_eq!(converted.text, "Text.\n");
        assert!(
            converted.diagnostics.is_empty(),
            "{:?}",
            converted.diagnostics
        );
    }
}

#[test]
fn a_definition_body_never_reaches_the_text() {
    // The body of a definition is not document content: it is the macro's *meaning*, and
    // it reaches the text only where the macro is used — which neither converter's
    // reading of this document does. A `#1` in it never reaches the text at all.
    let latex = r"\newcommand{\ket}[1]{\lvert #1 \rangle}between\def\x{body}after";
    assert_eq!(text(latex), "betweenafter\n");
    assert_eq!(
        declared_only().latex_to_text(latex).expect("parses").text,
        "betweenafter\n"
    );
}
