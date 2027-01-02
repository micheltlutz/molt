//! Accessibility helpers and a development-time audit.
//!
//! Beyond the attribute helpers (`aria_attr`, `set_role`) and the two constructors that make a
//! mistake hard (`iframe_titled` requires a title, `image` takes an `alt`), this module is a
//! linter with two entry points:
//!
//! | function | checks | with |
//! | --- | --- | --- |
//! | [`audit`] | a subtree | the rules a subtree can decide on its own |
//! | [`audit_document`] | a whole page | those, and the rules that need the page: its language and title, whether a `<label>` really points at a field, whether an `id` a label names exists once |
//!
//! Each [`A11yIssue`] carries the [`A11yRule`] that produced it, and [`A11yRule::wcag`] names
//! the WCAG success criterion the rule serves, so a report can say why a finding matters.
//!
//! Both are linters, not guarantees. They read the tree, not the page a browser lays out:
//! they cannot tell whether an `alt` is *useful*, whether a colour has enough contrast or
//! whether the focus order makes sense, and a [`Node::Raw`] is opaque to them.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::core::tags::{is_raw_text, is_valid_tag_name, is_void};
use crate::core::{Attribute, Element, Node};
use crate::document::Document;

/// A landmark or widget role, for [`Element::set_role`](crate::Element::set_role).
///
/// `set_role` accepts any string. This enum catches the typos while
/// [`Role::Custom`] keeps the door open for roles it does not know.
///
/// # Examples
/// ```
/// use molt::accessibility::Role;
/// use molt::prelude::*;
///
/// assert_eq!(
///     div().set_role(Role::Search).render(),
///     r#"<div role="search"></div>"#
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    /// `role="banner"` — the page header.
    Banner,
    /// `role="navigation"`.
    Navigation,
    /// `role="main"`.
    Main,
    /// `role="complementary"` — a sidebar.
    Complementary,
    /// `role="contentinfo"` — the page footer.
    Contentinfo,
    /// `role="search"`.
    Search,
    /// `role="form"`.
    Form,
    /// `role="region"`.
    Region,
    /// `role="button"`.
    Button,
    /// `role="dialog"`.
    Dialog,
    /// `role="alert"`.
    Alert,
    /// `role="status"`.
    Status,
    /// Any other role, passed through verbatim.
    Custom(String),
}

impl Role {
    /// The attribute value for this role.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Banner => "banner",
            Self::Navigation => "navigation",
            Self::Main => "main",
            Self::Complementary => "complementary",
            Self::Contentinfo => "contentinfo",
            Self::Search => "search",
            Self::Form => "form",
            Self::Region => "region",
            Self::Button => "button",
            Self::Dialog => "dialog",
            Self::Alert => "alert",
            Self::Status => "status",
            Self::Custom(role) => role,
        }
    }
}

/// So a [`Role`] goes where a role is set: `nav().set_role(Role::Navigation)`.
impl AsRef<str> for Role {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The check that produced an [`A11yIssue`].
///
/// The first five are what [`audit`] runs. [`audit_document`] runs every rule.
///
/// # Examples
/// ```
/// use molt::accessibility::{A11yRule, audit};
/// use molt::prelude::*;
///
/// let issues = audit(&img().attr("src", "/a.png").into());
/// assert_eq!(issues[0].rule, A11yRule::ImageAlt);
/// assert_eq!(issues[0].rule.as_str(), "image-alt");
/// assert_eq!(issues[0].rule.wcag(), "1.1.1");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum A11yRule {
    /// An `<img>`, an image button or, on a page, an `<area>` has no text alternative.
    ImageAlt,
    /// A `<button>` or an `<input type="button">` has no accessible name.
    ButtonName,
    /// An `<a href>` has no accessible name.
    LinkName,
    /// An `<iframe>` has no `title`.
    FrameTitle,
    /// A form field has no label.
    FieldLabel,
    /// The page does not say which language it is in. [`audit_document`] only.
    PageLanguage,
    /// The page has no `<title>`. [`audit_document`] only.
    PageTitle,
    /// The viewport `<meta>` stops the reader from zooming. [`audit_document`] only.
    ViewportZoom,
    /// An `id` that a label or an ARIA attribute refers to is on more than one element.
    /// [`audit_document`] only.
    DuplicateId,
    /// A `for`, `aria-labelledby` or `aria-describedby` names an `id` that is not on the page.
    /// [`audit_document`] only.
    BrokenReference,
    /// A heading has no text. [`audit_document`] only.
    EmptyHeading,
    /// A link, a button, a field or an element with a `tabindex` of 0 or more has
    /// `aria-hidden="true"`: the keyboard stops there and a screen reader says nothing.
    /// [`audit_document`] only.
    HiddenFocus,
}

impl A11yRule {
    /// A stable name for the rule, for a report or for filtering: `image-alt`, `link-name`.
    ///
    /// It is what the rule prints as, and what [`str::parse`] reads back.
    ///
    /// # Examples
    /// ```
    /// use molt::accessibility::A11yRule;
    ///
    /// assert_eq!(A11yRule::LinkName.as_str(), "link-name");
    /// assert_eq!(A11yRule::LinkName.to_string(), "link-name");
    /// assert_eq!("link-name".parse(), Ok(A11yRule::LinkName));
    /// ```
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ImageAlt => "image-alt",
            Self::ButtonName => "button-name",
            Self::LinkName => "link-name",
            Self::FrameTitle => "frame-title",
            Self::FieldLabel => "field-label",
            Self::PageLanguage => "page-language",
            Self::PageTitle => "page-title",
            Self::ViewportZoom => "viewport-zoom",
            Self::DuplicateId => "duplicate-id",
            Self::BrokenReference => "broken-reference",
            Self::EmptyHeading => "empty-heading",
            Self::HiddenFocus => "hidden-focus",
        }
    }

    /// The WCAG 2.2 success criterion the rule serves most directly, as its number.
    ///
    /// A finding is a reason to look, and fixing it is necessary for the criterion, not
    /// sufficient: a page can pass every rule here and still fail the criterion in a way
    /// only a person can see.
    ///
    /// # Examples
    /// ```
    /// use molt::accessibility::A11yRule;
    ///
    /// assert_eq!(A11yRule::ImageAlt.wcag(), "1.1.1");
    /// assert_eq!(A11yRule::PageLanguage.wcag(), "3.1.1");
    /// ```
    #[must_use]
    pub fn wcag(self) -> &'static str {
        match self {
            // Non-text Content.
            Self::ImageAlt => "1.1.1",
            // Info and Relationships.
            Self::BrokenReference => "1.3.1",
            // Resize Text.
            Self::ViewportZoom => "1.4.4",
            // Page Titled.
            Self::PageTitle => "2.4.2",
            // Link Purpose (In Context).
            Self::LinkName => "2.4.4",
            // Headings and Labels.
            Self::EmptyHeading => "2.4.6",
            // Language of Page.
            Self::PageLanguage => "3.1.1",
            // Name, Role, Value.
            Self::ButtonName
            | Self::FrameTitle
            | Self::FieldLabel
            | Self::DuplicateId
            | Self::HiddenFocus => "4.1.2",
        }
    }
}

impl std::fmt::Display for A11yRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The text was not the name of an [`A11yRule`].
///
/// The names are the ones [`A11yRule::as_str`] gives, in lower case: a list of rules to skip
/// that is read from a file or from the command line is checked as it is read.
///
/// # Examples
/// ```
/// use molt::accessibility::A11yRule;
///
/// let skipped: Result<Vec<A11yRule>, _> =
///     "empty-heading,frame-title".split(',').map(str::parse).collect();
/// assert_eq!(skipped, Ok(vec![A11yRule::EmptyHeading, A11yRule::FrameTitle]));
///
/// let error = "alt".parse::<A11yRule>().unwrap_err();
/// assert_eq!(
///     error.to_string(),
///     "\"alt\" is not an accessibility rule (image-alt, link-name, …)"
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseA11yRuleError(String);

impl std::fmt::Display for ParseA11yRuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:?} is not an accessibility rule (image-alt, link-name, …)",
            self.0
        )
    }
}

impl std::error::Error for ParseA11yRuleError {}

impl std::str::FromStr for A11yRule {
    type Err = ParseA11yRuleError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(match text {
            "image-alt" => Self::ImageAlt,
            "button-name" => Self::ButtonName,
            "link-name" => Self::LinkName,
            "frame-title" => Self::FrameTitle,
            "field-label" => Self::FieldLabel,
            "page-language" => Self::PageLanguage,
            "page-title" => Self::PageTitle,
            "viewport-zoom" => Self::ViewportZoom,
            "duplicate-id" => Self::DuplicateId,
            "broken-reference" => Self::BrokenReference,
            "empty-heading" => Self::EmptyHeading,
            "hidden-focus" => Self::HiddenFocus,
            other => return Err(ParseA11yRuleError(other.to_owned())),
        })
    }
}

/// Something in the tree that will be hard or impossible to use with assistive technology.
///
/// It prints as one line for a build log: the tag, the sentence, then the rule and the WCAG
/// success criterion it serves.
///
/// ```
/// use molt::accessibility::audit;
/// use molt::prelude::*;
///
/// let issues = audit(&img().attr("src", "/chart.png").into());
///
/// assert_eq!(
///     issues[0].to_string(),
///     "<img>: an image needs an alt attribute; pass an empty one if it is decorative \
///      (image-alt, WCAG 1.1.1)"
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct A11yIssue {
    /// The tag the problem was found on, as it was written.
    pub tag: String,
    /// What is wrong, in one sentence. Written for people; the wording may change.
    pub message: String,
    /// The check that found it.
    pub rule: A11yRule,
}

impl std::fmt::Display for A11yIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "<{}>: {} ({}, WCAG {})",
            self.tag,
            self.message,
            self.rule,
            self.rule.wcag()
        )
    }
}

/// Finds accessibility problems in a subtree.
///
/// The rules, which are the ones a subtree can decide without the rest of the page:
///
/// - `<img>` without an `alt` attribute, and an image button without a text alternative
/// - `<button>` with no accessible name
/// - `<iframe>` without a `title`
/// - `<a href>` with no accessible name
/// - `<input>` with no label: not inside a `<label>`, with no `aria-label`, `aria-labelledby`
///   or `title`, and no `id` a `<label>` elsewhere could point at. A hidden input, a submit
///   and a reset button need none. A `<label for>` labels the element it names, not the one
///   it wraps. Whether the label itself has text is not looked at.
///
/// An accessible name is text inside the element, the `alt` of an image inside it, an
/// `aria-label`, an `aria-labelledby` or, as a last resort, a `title`, on the element or on
/// one inside it. Three things are not a name: an empty `aria-label`, a placeholder, and text
/// no one is shown, which is what a `<style>`, a `<script>` or a `<template>` holds. Nothing
/// under `aria-hidden="true"` counts either, and a link, a button or a heading that is itself
/// hidden that way is not asked for a name, since it is not announced.
///
/// What cannot be read is taken at its word: a [`Node::Raw`] that is not blank, a custom
/// element (`<app-icon>`) and a `<slot>` count as content. What is not written is not read:
/// the children of a void element and everything under an unsafe tag name, which the writer
/// drops. Tags and attribute names are matched without regard to case, as a browser matches
/// them. Issues come in document order.
///
/// For a whole page use [`audit_document`], which also knows whether that `<label>` exists.
///
/// # Examples
/// ```
/// use molt::prelude::*;
/// use molt::accessibility::audit;
///
/// let good = image("/a.png", "A cat");
/// assert_eq!(audit(&good.clone().into()), Vec::new());
///
/// let bad = Node::from(img().attr("src", "/a.png"));
/// assert_eq!(audit(&bad).len(), 1);
///
/// // A link around a decorative image says nothing to a screen reader.
/// let icon_link = link_to("/home").child(image("/home.svg", ""));
/// assert_eq!(audit(&icon_link.into()).len(), 1);
/// ```
#[must_use]
pub fn audit(node: &Node) -> Vec<A11yIssue> {
    let mut auditor = Auditor::new(None);
    auditor.walk(Frame::Group {
        nodes: std::slice::from_ref(node),
        next: 0,
        named: false,
    });
    auditor.finish()
}

/// Finds accessibility problems in a whole page.
///
/// Runs the rules of [`audit`] over the `<head>` and the `<body>`, and the ones that need the
/// page:
///
/// - the page does not declare its language ([`Document::lang`], or a `lang` set with
///   [`Document::html_attr`])
/// - the `<head>` has no `<title>` with text in it
/// - the viewport `<meta>` has `user-scalable=no` or a `maximum-scale` below 2
/// - `<input>`, `<select>` or `<textarea>` with no label, where an `id` counts only when a
///   `<label for>` on the page points at it
/// - `<area href>` without an `alt`
/// - a `<label for>`, an `aria-labelledby` or an `aria-describedby` that names an `id` the
///   page does not have
/// - an `id` that one of those names, on more than one element
/// - a heading with no text
/// - a link, a button, a field or anything with a `tabindex` of 0 or more that has
///   `aria-hidden="true"`: the keyboard stops there and a screen reader says nothing. One
///   that cannot be reached is left alone: `tabindex="-1"`, `disabled` on it or on a
///   `<fieldset>` around it, `hidden` or `inert` on it or around it. So is everything *under*
///   a hidden element, whatever it says of itself: that is usually a closed dialog or menu
///   that the style sheet takes out of the page, and a tree does not show a style sheet.
///   Other things that take the focus (a `<summary>`, an `<iframe>`, `contenteditable`, media
///   controls) are not looked at
///
/// Raw markup is taken at its word here too. On a page that holds some ([`Node::Raw`] or
/// `raw_text` with a tag in it, outside a `<script>` or a `<style>`), the rules that say
/// something is missing stand down, because the raw markup may be where it is: a reference is
/// not reported as broken, a field with an `id` is taken to have its label, and raw markup in
/// the `<head>` is taken to hold the title.
///
/// The document is borrowed and walked with an explicit stack: nothing is cloned, and depth
/// costs heap, not stack.
///
/// # Examples
/// ```
/// use molt::accessibility::{A11yRule, audit_document};
/// use molt::prelude::*;
/// use molt::Document;
///
/// let page = Document::new(None).body_children([
///     label_for("email").text("E-mail"),
///     input_named("email", "email").set_id("e-mail"),
/// ]);
/// let rules: Vec<A11yRule> = audit_document(&page).iter().map(|issue| issue.rule).collect();
/// assert_eq!(
///     rules,
///     [
///         A11yRule::PageLanguage,
///         A11yRule::PageTitle,
///         // The label points at `email`; the field is `e-mail`.
///         A11yRule::BrokenReference,
///         A11yRule::FieldLabel,
///     ]
/// );
/// ```
#[must_use]
pub fn audit_document(document: &Document) -> Vec<A11yIssue> {
    let page = PageIndex::of(document);
    let raw_in_head = page.raw_in_head;
    let mut auditor = Auditor::new(Some(page));
    // An id on `<html>` is the first with its name.
    if let Some(id) = id(&document.html_attributes) {
        auditor.seen.insert(id);
    }
    // `<html>` is around everything, so what it says of itself holds for the whole page.
    auditor.hidden_depth = usize::from(hides(&document.html_attributes));
    auditor.closed_depth = usize::from(closes(&document.html_attributes));

    let declared = document.lang.as_deref().is_some_and(|lang| !is_blank(lang))
        || document.html_attributes.iter().any(|attribute| {
            attribute.key().eq_ignore_ascii_case("lang") && !is_blank(attribute.value())
        });
    if !declared {
        auditor.report(
            "html",
            A11yRule::PageLanguage,
            "the page does not say which language it is in; pass one to Document::new",
        );
    }

    auditor.walk_element(&document.head);
    // Raw markup in the head may be the title, and is taken at its word.
    if !auditor.titled && !raw_in_head {
        auditor.report(
            "head",
            A11yRule::PageTitle,
            "the page needs a title element with text in it",
        );
    }
    auditor.walk_element(&document.body);
    auditor.finish()
}

/// What a page-wide rule has to know before the walk: every `id`, and which of them something
/// refers to.
///
/// It reads the page that is written, as the walk does: nothing inside a void element or under
/// an unsafe tag name, which the writer drops.
struct PageIndex<'a> {
    ids: HashSet<&'a str>,
    /// The ids a `<label for>` points at.
    labelled: HashSet<&'a str>,
    /// The ids a `for`, an `aria-labelledby` or an `aria-describedby` names.
    referenced: HashSet<&'a str>,
    /// Whether the page holds raw markup. An id or a label may be in it, where this index
    /// cannot see, so the rules that say one is missing are not applied to such a page.
    raw: bool,
    /// Whether the `<head>` does, where it may be the `<title>`.
    raw_in_head: bool,
}

/// The nodes still to read at one level, and whether raw text there is text to the parser.
type Level<'a> = (std::slice::Iter<'a, Node>, bool);

impl<'a> PageIndex<'a> {
    fn of(document: &'a Document) -> Self {
        let mut index = Self {
            ids: HashSet::new(),
            labelled: HashSet::new(),
            referenced: HashSet::new(),
            raw: false,
            raw_in_head: false,
        };
        if let Some(id) = id(&document.html_attributes) {
            index.ids.insert(id);
        }
        index.read_tree(&document.head);
        index.raw_in_head = index.raw;
        index.read_tree(&document.body);
        index
    }

    /// Reads `root` and everything written below it, with an explicit stack.
    fn read_tree(&mut self, root: &'a Element) {
        let mut stack: Vec<Level<'a>> = Vec::new();
        self.read(root, false, &mut stack);
        while let Some((nodes, in_text)) = stack.last_mut() {
            let in_text = *in_text;
            match nodes.next() {
                None => {
                    stack.pop();
                }
                Some(Node::Element(element)) => self.read(element, in_text, &mut stack),
                Some(Node::Fragment(nodes)) => stack.push((nodes.iter(), in_text)),
                Some(Node::Raw(text)) => self.raw |= !in_text && holds_markup(text),
                Some(Node::Text(_) | Node::Comment(_)) => {}
            }
        }
    }

    fn read(&mut self, element: &'a Element, in_text: bool, stack: &mut Vec<Level<'a>>) {
        if !is_valid_tag_name(element.tag()) {
            return;
        }
        if let Some(id) = id(element.attributes()) {
            self.ids.insert(id);
        }
        for (key, id) in references(element) {
            self.referenced.insert(id);
            if key == "for" {
                self.labelled.insert(id);
            }
        }
        if !writes_inside(element) {
            return;
        }
        // A script, a style sheet and the like are text to the parser: a `<` in one starts no
        // element, so nothing in it can be the id or the label a rule is looking for.
        let in_text = in_text || is_raw_text(element.tag());
        self.raw |= !in_text && element.content().is_some_and(holds_markup);
        stack.push((element.children().iter(), in_text));
    }
}

/// Whether text that was given raw holds a tag. Escaped text never holds a `<`, so the content
/// of an element that does was given raw.
fn holds_markup(text: &str) -> bool {
    text.contains('<')
}

/// Whether the writer writes what is inside `element`: it drops the content and the children
/// of a void or a self-closing one.
fn writes_inside(element: &Element) -> bool {
    !(is_void(element.tag()) || element.is_self_closing())
}

/// The ids `element` refers to, each with the attribute that names it.
///
/// A `for` holds one id and counts on a `<label>` only; on an `<output>` it is another
/// attribute. The two ARIA attributes hold a list, split at ASCII white space as HTML splits
/// it: an ideographic space is part of an id.
fn references(element: &Element) -> impl Iterator<Item = (&'static str, &str)> {
    let is_label = element.tag().eq_ignore_ascii_case("label");
    let one = attribute(element, "for")
        .filter(|id| is_label && !id.is_empty())
        .map(|id| ("for", id));
    let many = ["aria-labelledby", "aria-describedby"]
        .into_iter()
        .filter_map(move |key| attribute(element, key).map(|value| (key, value)))
        .flat_map(|(key, value)| value.split_ascii_whitespace().map(move |id| (key, id)));
    one.into_iter().chain(many)
}

/// An element, or a fragment, whose children are being visited.
///
/// `named` collects whether anything below gave it an accessible name. It is known only when
/// the last child has been visited, so the checks run on the way out, in one pass: asking
/// each link for its name on the way in would walk its subtree again, which is quadratic in a
/// chain of nested links.
enum Frame<'a> {
    Element {
        element: &'a Element,
        next: usize,
        named: bool,
        /// Where the element stands in the document, so issues can be put back in that order.
        order: usize,
        /// Whether an element before this one has its id.
        duplicate: bool,
    },
    Group {
        nodes: &'a [Node],
        next: usize,
        named: bool,
    },
}

struct Auditor<'a> {
    /// `Some` when a whole page is audited.
    page: Option<PageIndex<'a>>,
    issues: Vec<(usize, A11yIssue)>,
    /// The ids met so far, to find the second element with one.
    seen: HashSet<&'a str>,
    /// How many `<label>` elements without a `for` enclose the element being visited.
    label_depth: usize,
    /// How many elements with `aria-hidden="true"` enclose it, itself included.
    hidden_depth: usize,
    /// How many elements with `hidden` or `inert` enclose it, itself included: nothing in
    /// them takes the focus.
    closed_depth: usize,
    /// How many `<fieldset disabled>` enclose it: the controls in them are disabled.
    disabled_depth: usize,
    /// Whether a `<title>` with text was met.
    titled: bool,
    order: usize,
}

impl<'a> Auditor<'a> {
    fn new(page: Option<PageIndex<'a>>) -> Self {
        Self {
            page,
            issues: Vec::new(),
            seen: HashSet::new(),
            label_depth: 0,
            hidden_depth: 0,
            closed_depth: 0,
            disabled_depth: 0,
            titled: false,
            order: 0,
        }
    }

    /// The issues in document order. The checks run as each element is left, which is after
    /// its descendants, so they are sorted back by where each element started.
    fn finish(mut self) -> Vec<A11yIssue> {
        self.issues.sort_by_key(|(order, _)| *order);
        self.issues.into_iter().map(|(_, issue)| issue).collect()
    }

    /// An issue that belongs to the page, placed where the walk stands now.
    fn report(&mut self, tag: &str, rule: A11yRule, message: &str) {
        let order = self.order;
        self.order += 1;
        self.push(order, tag, rule, message.to_string());
    }

    fn push(&mut self, order: usize, tag: &str, rule: A11yRule, message: String) {
        self.issues.push((
            order,
            A11yIssue {
                tag: tag.to_string(),
                message,
                rule,
            },
        ));
    }

    fn walk_element(&mut self, element: &'a Element) {
        if is_valid_tag_name(element.tag()) {
            let frame = self.enter(element);
            self.walk(frame);
        }
    }

    /// Visits everything below `start` with an explicit stack: the renderer is iterative so
    /// that a 100,000-level tree is safe to render, and an audit that recursed would abort the
    /// process on the same tree.
    fn walk(&mut self, start: Frame<'a>) {
        let mut stack = vec![start];
        loop {
            let child = match stack.last_mut() {
                None => break,
                Some(Frame::Element { element, next, .. }) => {
                    let element: &'a Element = element;
                    *next += 1;
                    element.children().get(*next - 1)
                }
                Some(Frame::Group { nodes, next, .. }) => {
                    let nodes: &'a [Node] = nodes;
                    *next += 1;
                    nodes.get(*next - 1)
                }
            };
            match child {
                Some(Node::Text(text) | Node::Raw(text)) => {
                    // Raw markup cannot be read, so it is taken at its word: an inline SVG
                    // passed as a string counts as content.
                    if !is_blank(text) {
                        mark_named(&mut stack);
                    }
                }
                Some(Node::Comment(_)) => {}
                Some(Node::Fragment(nodes)) => stack.push(Frame::Group {
                    nodes,
                    next: 0,
                    named: false,
                }),
                Some(Node::Element(element)) => {
                    // An unsafe tag name writes nothing, the element's subtree included, so
                    // there is nothing there to read.
                    if is_valid_tag_name(element.tag()) {
                        let frame = self.enter(element);
                        stack.push(frame);
                    }
                }
                None => {
                    let names_its_parent = match stack.pop() {
                        Some(Frame::Element {
                            element,
                            named,
                            order,
                            duplicate,
                            ..
                        }) => self.leave(element, named, order, duplicate),
                        Some(Frame::Group { named, .. }) => named,
                        None => false,
                    };
                    if names_its_parent {
                        mark_named(&mut stack);
                    }
                }
            }
        }
    }

    fn enter(&mut self, element: &'a Element) -> Frame<'a> {
        let order = self.order;
        self.order += 1;
        if wraps_as_label(element) {
            self.label_depth += 1;
        }
        if is_hidden(element) {
            self.hidden_depth += 1;
        }
        if is_closed(element) {
            self.closed_depth += 1;
        }
        if is_disabled_fieldset(element) {
            self.disabled_depth += 1;
        }
        // Decided on the way in, so that of two nested elements with one id the outer is the
        // first and the inner is the one reported.
        let duplicate =
            self.page.is_some() && id(element.attributes()).is_some_and(|id| !self.seen.insert(id));
        // What a void or a self-closing element was given is not written, so it is not read.
        let writes_inside = writes_inside(element);
        Frame::Element {
            element,
            next: if writes_inside {
                0
            } else {
                element.children().len()
            },
            named: writes_inside && element.content().is_some_and(|text| !is_blank(text)),
            order,
            duplicate,
        }
    }

    /// Runs the checks for `element`, whose content is `named_inside` or not, and answers
    /// whether it gives a name to the element around it.
    fn leave(
        &mut self,
        element: &'a Element,
        named_inside: bool,
        order: usize,
        duplicate: bool,
    ) -> bool {
        let tag = lower(element.tag());
        let tag = tag.as_ref();
        // Whether the element, or one around it, is kept from assistive technology. Nothing
        // there is announced, so nothing there is asked for a name.
        let hidden = self.hidden_depth > 0;
        // The outermost element that says so: the hidden part of the page starts at it.
        let hides_a_part = is_hidden(element) && self.hidden_depth == 1;
        if is_hidden(element) {
            self.hidden_depth = self.hidden_depth.saturating_sub(1);
        }
        let closed = self.closed_depth > 0;
        if is_closed(element) {
            self.closed_depth = self.closed_depth.saturating_sub(1);
        }
        let in_disabled_fieldset = self.disabled_depth > 0;
        if is_disabled_fieldset(element) {
            self.disabled_depth = self.disabled_depth.saturating_sub(1);
        }
        if wraps_as_label(element) {
            self.label_depth = self.label_depth.saturating_sub(1);
        }

        let labelled = has_text(element, "aria-label") || has_text(element, "aria-labelledby");
        let titled = has_text(element, "title");
        let named = named_inside || labelled || titled;
        let on_page = self.page.is_some();

        let found: Option<(A11yRule, &str)> = match tag {
            "img" if attribute(element, "alt").is_none() => Some((
                A11yRule::ImageAlt,
                "an image needs an alt attribute; pass an empty one if it is decorative",
            )),
            "area"
                if on_page
                    && attribute(element, "href").is_some()
                    && !has_text(element, "alt")
                    && !labelled =>
            {
                Some((
                    A11yRule::ImageAlt,
                    "an area of an image map needs an alt attribute saying where it leads",
                ))
            }
            "iframe" if !titled => Some((
                A11yRule::FrameTitle,
                "an iframe needs a title describing its content",
            )),
            "button" if !named && !hidden => Some((
                A11yRule::ButtonName,
                "a button needs text content or an aria-label",
            )),
            "a" if attribute(element, "href").is_some() && !named && !hidden => Some((
                A11yRule::LinkName,
                "a link needs text content or an aria-label",
            )),
            "input" => self.check_input(element, labelled || titled),
            "select" | "textarea" if on_page => self.check_field(element, labelled || titled),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if on_page && !named && !hidden => Some((
                A11yRule::EmptyHeading,
                "a heading needs text; an empty one is still announced as a heading",
            )),
            "meta" if on_page && blocks_zoom(element) => Some((
                A11yRule::ViewportZoom,
                "the viewport stops zooming: drop user-scalable=no and any maximum-scale below 2",
            )),
            _ => None,
        };
        if let Some((rule, message)) = found {
            self.push(order, element.tag(), rule, message.to_string());
        }
        // Asked of the element that says it is hidden, not of what is under one: a hidden
        // container is usually a closed dialog or menu that the style sheet takes out of the
        // page, and a tree does not show a style sheet.
        if on_page && hides_a_part && !closed && takes_focus(tag, element, in_disabled_fieldset) {
            self.push(
                order,
                element.tag(),
                A11yRule::HiddenFocus,
                "the keyboard stops on an element that aria-hidden keeps from a screen reader; \
                 add tabindex=\"-1\" or drop the aria-hidden"
                    .to_string(),
            );
        }
        if tag == "title" && named_inside {
            self.titled = true;
        }
        self.check_ids(element, order, duplicate);

        // What the element adds to the name of the one around it: its content, its own label
        // or title, or an image's alternative.
        //
        // A style sheet, a script and a template hold text no one is shown, so they add
        // nothing. A custom element shows what its script decides and a `<slot>` what the page
        // that uses the component puts there: neither can be read from here, so like raw
        // markup they are taken at their word.
        let unseen = matches!(tag, "script" | "style" | "template");
        let opaque = tag.contains('-') || tag == "slot";
        let alternative = tag == "img" && has_text(element, "alt");
        !hidden && !unseen && (named || opaque || alternative)
    }

    fn check_input(&self, element: &Element, named: bool) -> Option<(A11yRule, &'static str)> {
        let kind =
            attribute(element, "type").map_or(Cow::Borrowed("text"), |kind| lower(kind.trim()));
        match kind.as_ref() {
            // Never shown, or named by the browser ("Submit", "Reset").
            "hidden" | "submit" | "reset" => None,
            "button" if named || has_text(element, "value") => None,
            "button" => Some((
                A11yRule::ButtonName,
                "an input button needs a value or an aria-label",
            )),
            "image" if named || has_text(element, "alt") => None,
            "image" => Some((
                A11yRule::ImageAlt,
                "an image button needs an alt attribute saying what it does",
            )),
            _ => self.check_field(element, named),
        }
    }

    /// A field is labelled by a `<label>` around it, by one that points at its `id`, or by an
    /// `aria-label`, an `aria-labelledby` or a `title` (`named`). A placeholder is not a label:
    /// it is gone as soon as the reader types.
    fn check_field(&self, element: &Element, named: bool) -> Option<(A11yRule, &'static str)> {
        if named || self.label_depth > 0 {
            return None;
        }
        match (id(element.attributes()), &self.page) {
            // A subtree cannot know: the label may be in the rest of the page.
            (Some(_), None) => None,
            // Nor can a page with raw markup in it, where the label may be.
            (Some(id), Some(page)) if page.labelled.contains(id) || page.raw => None,
            (Some(_), Some(_)) => Some((
                A11yRule::FieldLabel,
                "no label on the page points at this field's id",
            )),
            (None, _) => Some((
                A11yRule::FieldLabel,
                "a field needs a label around it, one that points at its id, or an aria-label",
            )),
        }
    }

    /// The page-wide rules about ids: one that a label or an ARIA attribute refers to is on
    /// one element, and every reference finds its id.
    fn check_ids(&mut self, element: &'a Element, order: usize, duplicate: bool) {
        let Some(page) = &self.page else { return };
        let mut found = Vec::new();
        let repeated =
            id(element.attributes()).filter(|id| duplicate && page.referenced.contains(id));
        if let Some(id) = repeated {
            let referred = "and a label or an aria attribute refers to it";
            found.push((
                A11yRule::DuplicateId,
                format!("the id \"{id}\" is on more than one element, {referred}"),
            ));
        }
        // Raw markup may hold the id, and is taken at its word.
        if !page.raw {
            for (key, id) in references(element) {
                if !page.ids.contains(id) {
                    found.push((
                        A11yRule::BrokenReference,
                        format!("{key} names the id \"{id}\", which is not on the page"),
                    ));
                }
            }
        }
        for (rule, message) in found {
            self.push(order, element.tag(), rule, message);
        }
    }
}

/// Records that the innermost open element or fragment has an accessible name.
fn mark_named(stack: &mut [Frame<'_>]) {
    if let Some(Frame::Element { named, .. } | Frame::Group { named, .. }) = stack.last_mut() {
        *named = true;
    }
}

/// The value of the first attribute called `name`, as it was stored. The name is matched
/// without regard to case; a boolean attribute reads as `""`.
fn attribute<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    named(element.attributes(), name)
}

fn named<'a>(attributes: &'a [Attribute], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|attribute| attribute.key().eq_ignore_ascii_case(name))
        .map(Attribute::value)
}

/// The `id` among `attributes`. An empty one is no id; any other value is, white space
/// included, since a `for` is compared with it as it is.
fn id(attributes: &[Attribute]) -> Option<&str> {
    named(attributes, "id").filter(|id| !id.is_empty())
}

/// Whether `element` is a `<label>` for what it wraps. One with a `for` labels the element
/// that has that id, wherever it is, and not its own content.
fn wraps_as_label(element: &Element) -> bool {
    element.tag().eq_ignore_ascii_case("label") && attribute(element, "for").is_none()
}

/// Whether the keyboard stops on `element`: a link, a button or a field, unless it is disabled
/// or taken out of the tab order, and anything given a `tabindex` of 0 or more.
fn takes_focus(tag: &str, element: &Element, in_disabled_fieldset: bool) -> bool {
    let is_control = matches!(tag, "button" | "input" | "select" | "textarea");
    let disabled = (is_control && in_disabled_fieldset)
        || ((is_control || tag == "fieldset") && attribute(element, "disabled").is_some());
    let never_shown = tag == "input"
        && attribute(element, "type")
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("hidden"));
    // A `tabindex` does not bring either of these back.
    if never_shown || disabled {
        return false;
    }
    if let Some(reachable) = attribute(element, "tabindex").and_then(in_tab_order) {
        return reachable;
    }
    match tag {
        "a" | "area" => attribute(element, "href").is_some(),
        _ => is_control,
    }
}

/// Whether a `tabindex` leaves its element in the tab order, read as HTML reads an integer:
/// white space, a sign, then digits, and whatever follows them ignored. `None` when there is
/// no number there, which leaves the element as it is without the attribute; a number too
/// large for 32 bits is taken as none, the reading that reports less.
fn in_tab_order(tabindex: &str) -> Option<bool> {
    let value = tabindex.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let sign = usize::from(value.starts_with(['-', '+']));
    let digits = value[sign..].bytes().take_while(u8::is_ascii_digit).count();
    value[..sign + digits]
        .parse::<i32>()
        .ok()
        .map(|position| position >= 0)
}

/// Whether `element` says that assistive technology is not to see it.
fn is_hidden(element: &Element) -> bool {
    hides(element.attributes())
}

fn hides(attributes: &[Attribute]) -> bool {
    named(attributes, "aria-hidden").is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
}

/// Whether `element` takes itself and what is in it away from the reader and the keyboard
/// alike: `hidden` is not rendered and `inert` is not reached.
fn is_closed(element: &Element) -> bool {
    closes(element.attributes())
}

fn closes(attributes: &[Attribute]) -> bool {
    named(attributes, "hidden").is_some() || named(attributes, "inert").is_some()
}

/// Whether `element` is a `<fieldset disabled>`, which disables the controls inside it.
fn is_disabled_fieldset(element: &Element) -> bool {
    element.tag().eq_ignore_ascii_case("fieldset") && attribute(element, "disabled").is_some()
}

/// Whether `element` has the attribute `name` with something in it.
fn has_text(element: &Element, name: &str) -> bool {
    attribute(element, name).is_some_and(|value| !is_blank(value))
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// `text` in lower case, borrowed when it already is, which a tag nearly always is.
fn lower(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(text.to_ascii_lowercase())
    } else {
        Cow::Borrowed(text)
    }
}

/// Whether a `<meta name="viewport">` keeps the reader from zooming: `user-scalable` is `no`
/// or a number between -1 and 1, or `maximum-scale` is a number from 0 to below 2. Text has to
/// reach 200% (WCAG 1.4.4).
fn blocks_zoom(meta: &Element) -> bool {
    if !attribute(meta, "name").is_some_and(|name| name.trim().eq_ignore_ascii_case("viewport")) {
        return false;
    }
    let Some(content) = attribute(meta, "content") else {
        return false;
    };
    viewport_settings(content).into_iter().any(|(key, value)| {
        let number = leading_number(value);
        if key.eq_ignore_ascii_case("user-scalable") {
            value.eq_ignore_ascii_case("no") || number.is_some_and(|scale| scale.abs() < 1.0)
        } else if key.eq_ignore_ascii_case("maximum-scale") {
            // A negative scale is not a scale: the browser drops the setting.
            number.is_some_and(|scale| (0.0..2.0).contains(&scale))
        } else {
            false
        }
    })
}

/// The `key=value` settings of a viewport `content`, split where a browser splits them: at
/// commas, semicolons and white space, with white space allowed around the `=`.
fn viewport_settings(content: &str) -> Vec<(&str, &str)> {
    let bytes = content.as_bytes();
    let separates = |byte: u8| byte.is_ascii_whitespace() || byte == b',' || byte == b';';
    let in_a_word = |byte: u8| !separates(byte) && byte != b'=';
    // Every byte these stop at is ASCII, so each position is a character boundary.
    let skip = |mut at: usize, test: &dyn Fn(u8) -> bool| {
        while bytes.get(at).is_some_and(|byte| test(*byte)) {
            at += 1;
        }
        at
    };

    let mut settings = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let key_start = skip(at, &|byte| !in_a_word(byte));
        let key_end = skip(key_start, &in_a_word);
        at = skip(key_end, &|byte| byte.is_ascii_whitespace());
        if bytes.get(at) != Some(&b'=') {
            continue;
        }
        let value_start = skip(at + 1, &|byte| byte.is_ascii_whitespace());
        at = skip(value_start, &in_a_word);
        settings.push((&content[key_start..key_end], &content[value_start..at]));
    }
    settings
}

/// The number `value` starts with, which is how a browser reads a viewport value: `1.0x` is 1.
fn leading_number(value: &str) -> Option<f64> {
    let bytes = value.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut end = digits(usize::from(matches!(bytes.first(), Some(b'+' | b'-'))));
    if bytes.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    value[..end].parse().ok()
}

/// Panics in debug builds if the subtree has accessibility problems.
///
/// Compiled away entirely in release builds, so it costs nothing in production.
///
/// # Panics
/// In debug builds, if [`audit`] reports any issue.
pub fn debug_assert_accessible(node: &Node) {
    if cfg!(debug_assertions) {
        let issues = audit(node);
        assert!(
            issues.is_empty(),
            "accessibility audit found {} issue(s): {:?}",
            issues.len(),
            issues
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Render;
    use crate::elements::{
        a, button, button_typed, div, form, h1, h2, header, hidden_input, iframe, iframe_titled,
        image, img, input, input_named, label, label_for, link_to, main_tag, meta, nav, p, script,
        select_named, span, strong, style, textarea_named, title,
    };

    #[test]
    fn an_image_without_alt_is_reported() {
        let issues = audit(&img().attr("src", "/a.png").into());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].tag, "img");
    }

    #[test]
    fn an_image_with_an_empty_alt_is_accepted_as_decorative() {
        assert_eq!(audit(&image("/a.png", "").into()), Vec::new());
    }

    #[test]
    fn an_iframe_without_a_title_is_reported() {
        assert_eq!(audit(&iframe().attr("src", "/e").into()).len(), 1);
        assert_eq!(audit(&iframe_titled("/e", "A map").into()), Vec::new());
    }

    #[test]
    fn a_button_needs_text_or_a_label() {
        assert_eq!(audit(&button().into()).len(), 1);
        assert_eq!(audit(&button().text("Send").into()), Vec::new());
        assert_eq!(
            audit(&button().aria_attr("label", "Send").into()),
            Vec::new()
        );
    }

    #[test]
    fn a_link_needs_an_accessible_name() {
        assert_eq!(audit(&a().attr("href", "/x").into()).len(), 1);
        assert_eq!(audit(&link_to("/x").text("Home").into()), Vec::new());
        assert_eq!(
            audit(&link_to("/x").child(image("/i.png", "Home")).into()),
            Vec::new()
        );
    }

    #[test]
    fn an_input_needs_something_a_label_can_attach_to() {
        assert_eq!(audit(&input().attr("type", "email").into()).len(), 1);
        assert_eq!(audit(&input().attr("id", "email").into()), Vec::new());
        assert_eq!(
            audit(&input().aria_attr("label", "E-mail").into()),
            Vec::new()
        );
    }

    #[test]
    fn the_audit_descends_into_children_and_fragments() {
        let tree = div().child(div().child(img().attr("src", "/a.png")));
        assert_eq!(audit(&tree.into()).len(), 1);

        let fragment = Node::fragment([img().attr("src", "/a.png").into(), button().into()]);
        assert_eq!(audit(&fragment).len(), 2);
    }

    #[test]
    fn a_clean_page_reports_nothing() {
        let tree = div()
            .child(image("/a.png", "A cat"))
            .child(button().text("Send"))
            .child(link_to("/x").text("Home"));
        assert_eq!(audit(&tree.into()), Vec::new());
    }

    fn rules(node: impl Into<Node>) -> Vec<A11yRule> {
        audit(&node.into()).iter().map(|issue| issue.rule).collect()
    }

    #[test]
    fn an_input_the_reader_never_meets_or_that_names_itself_needs_no_label() {
        assert_eq!(rules(hidden_input("_csrf", "t0ken")), []);
        assert_eq!(rules(input().attr("type", "submit")), []);
        assert_eq!(rules(input().attr("type", "RESET")), []);
        assert_eq!(
            rules(input().attr("type", "button").attr("value", "Add")),
            []
        );
        assert_eq!(
            rules(input().attr("type", "button")),
            [A11yRule::ButtonName]
        );
    }

    #[test]
    fn an_input_inside_a_label_is_labelled() {
        let wrapped = label().text("Name").child(input_named("text", "name"));
        assert_eq!(rules(wrapped), []);
        // The label ends where it ends: a field after it is not inside it.
        let after = div()
            .child(label().text("Name"))
            .child(input_named("text", "name"));
        assert_eq!(rules(after), [A11yRule::FieldLabel]);
    }

    #[test]
    fn a_title_is_a_name_of_last_resort() {
        assert_eq!(rules(input().attr("title", "Search")), []);
        assert_eq!(rules(button().attr("title", "Close")), []);
        assert_eq!(rules(link_to("/x").attr("title", "Home")), []);
        assert_eq!(rules(input().attr("title", " ")), [A11yRule::FieldLabel]);
    }

    #[test]
    fn a_placeholder_is_not_a_label() {
        assert_eq!(
            rules(input().attr("placeholder", "E-mail")),
            [A11yRule::FieldLabel]
        );
    }

    #[test]
    fn a_link_whose_only_content_is_a_decorative_image_has_no_name() {
        assert_eq!(
            rules(link_to("/x").child(image("/i.png", ""))),
            [A11yRule::LinkName]
        );
        assert_eq!(rules(link_to("/x").child(span())), [A11yRule::LinkName]);
        assert_eq!(
            rules(link_to("/x").child(span().child(strong().text("Home")))),
            []
        );
    }

    #[test]
    fn an_icon_button_needs_a_label_or_a_titled_icon() {
        let icon = || Element::new("svg").child(Element::new("path").attr("d", "M0 0"));
        assert_eq!(rules(button().child(icon())), [A11yRule::ButtonName]);
        assert_eq!(
            rules(button().aria_attr("label", "Close").child(icon())),
            []
        );
        let titled = Element::new("svg").child(title().text("Close"));
        assert_eq!(rules(button().child(titled)), []);
        assert_eq!(
            rules(button().child(icon().aria_attr("label", "Close"))),
            []
        );
    }

    #[test]
    fn an_empty_aria_label_is_not_a_name() {
        assert_eq!(
            rules(button().aria_attr("label", "")),
            [A11yRule::ButtonName]
        );
        assert_eq!(
            rules(input().aria_attr("label", "  ")),
            [A11yRule::FieldLabel]
        );
    }

    #[test]
    fn text_hidden_from_assistive_technology_is_not_a_name() {
        let hidden = span().aria_attr("hidden", "true").text("×");
        assert_eq!(rules(button().child(hidden)), [A11yRule::ButtonName]);
        let shown = span().aria_attr("hidden", "false").text("Close");
        assert_eq!(rules(button().child(shown)), []);
    }

    #[test]
    fn tags_and_attribute_names_are_matched_without_regard_to_case() {
        assert_eq!(
            rules(Element::new("IMG").attr("src", "/a.png")),
            [A11yRule::ImageAlt]
        );
        assert_eq!(
            rules(
                Element::new("Img")
                    .attr("src", "/a.png")
                    .attr("ALT", "A cat")
            ),
            []
        );
    }

    #[test]
    fn an_image_button_needs_an_alt_not_an_id() {
        let go = input().attr("type", "image").attr("src", "/go.png");
        assert_eq!(rules(go.clone().attr("id", "go")), [A11yRule::ImageAlt]);
        assert_eq!(rules(go.attr("alt", "Search")), []);
    }

    #[test]
    fn an_anchor_without_an_href_is_not_a_link() {
        assert_eq!(rules(a().set_id("top")), []);
        assert_eq!(rules(a().attr("href", "#top")), [A11yRule::LinkName]);
    }

    #[test]
    fn an_iframe_with_a_blank_title_is_reported() {
        assert_eq!(rules(iframe_titled("/e", " ")), [A11yRule::FrameTitle]);
    }

    /// A void element writes no children, so what was added to one names nothing.
    #[test]
    fn what_a_void_or_self_closing_element_drops_is_not_a_name() {
        let dropped = div().self_closing(true).text("Home");
        assert_eq!(rules(link_to("/x").child(dropped)), [A11yRule::LinkName]);
    }

    #[test]
    fn a_custom_element_is_taken_at_its_word() {
        let icon = || Element::new("app-icon").attr("name", "home");
        assert_eq!(rules(link_to("/").child(icon())), []);
        assert_eq!(rules(button().child(icon())), []);

        // Unless the page itself says that it is not there for a screen reader.
        assert_eq!(
            rules(link_to("/").child(icon().aria_attr("hidden", "true"))),
            [A11yRule::LinkName]
        );
        // An ordinary empty element is still nothing to read.
        assert_eq!(rules(link_to("/").child(span())), [A11yRule::LinkName]);
    }

    #[test]
    fn issues_come_in_document_order() {
        let tree = div()
            .child(link_to("/x").child(img().attr("src", "/a.png")))
            .child(button());
        assert_eq!(
            rules(tree),
            [A11yRule::LinkName, A11yRule::ImageAlt, A11yRule::ButtonName]
        );
    }

    #[test]
    fn every_issue_names_its_rule_and_the_criterion_it_serves() {
        let issues = audit(&img().attr("src", "/a.png").into());
        assert_eq!(issues[0].rule, A11yRule::ImageAlt);
        assert_eq!(issues[0].rule.as_str(), "image-alt");
        assert_eq!(issues[0].rule.wcag(), "1.1.1");
        assert_eq!(A11yRule::ViewportZoom.to_string(), "viewport-zoom");
    }

    /// The rules a subtree cannot decide are left to `audit_document`: a label for this
    /// `<select>` may be in the part of the page the caller did not pass.
    #[test]
    fn a_subtree_audit_keeps_to_what_a_subtree_can_decide() {
        assert_eq!(rules(select_named("city")), []);
        assert_eq!(rules(textarea_named("bio")), []);
        assert_eq!(rules(h1()), []);
        assert_eq!(rules(label_for("nowhere").text("Name")), []);
        assert_eq!(
            rules(
                meta()
                    .attr("name", "viewport")
                    .attr("content", "user-scalable=no")
            ),
            []
        );
    }

    fn page(body: impl IntoIterator<Item = Element>) -> Document {
        Document::new(Some("en"))
            .head_children([title().text("A page")])
            .body_children(body)
    }

    fn page_rules(document: &Document) -> Vec<A11yRule> {
        audit_document(document)
            .iter()
            .map(|issue| issue.rule)
            .collect()
    }

    #[test]
    fn a_page_without_a_language_or_a_title_is_reported() {
        let bare = Document::new(None).body_children([p().text("Hi")]);
        let issues = audit_document(&bare);
        assert_eq!(
            issues.iter().map(|issue| issue.rule).collect::<Vec<_>>(),
            [A11yRule::PageLanguage, A11yRule::PageTitle]
        );
        assert_eq!(issues[0].tag, "html");
        assert_eq!(issues[1].tag, "head");

        assert_eq!(page_rules(&page([p().text("Hi")])), []);
        let blank = Document::new(Some(" ")).head_children([title().text("  ")]);
        assert_eq!(
            page_rules(&blank),
            [A11yRule::PageLanguage, A11yRule::PageTitle]
        );
        let by_attribute = Document::new(None)
            .html_attr("lang", "pt-BR")
            .head_children([title().text("Olá")]);
        assert_eq!(page_rules(&by_attribute), []);
    }

    /// An SVG `<title>` in the body names its icon, not the page.
    #[test]
    fn a_title_outside_the_head_does_not_title_the_page() {
        let icon = Element::new("svg").child(title().text("Logo"));
        let document = Document::new(Some("en")).body_children([icon]);
        assert_eq!(page_rules(&document), [A11yRule::PageTitle]);
    }

    #[test]
    fn on_a_page_a_field_needs_a_label_that_is_really_there() {
        let orphan = page([input_named("email", "email").set_id("email")]);
        assert_eq!(page_rules(&orphan), [A11yRule::FieldLabel]);

        let labelled = page([
            label_for("email").text("E-mail"),
            input_named("email", "email").set_id("email"),
        ]);
        assert_eq!(page_rules(&labelled), []);

        let controls = page([select_named("city"), textarea_named("bio")]);
        let issues = audit_document(&controls);
        assert_eq!(
            issues
                .iter()
                .map(|issue| (issue.rule, issue.tag.as_str()))
                .collect::<Vec<_>>(),
            [
                (A11yRule::FieldLabel, "select"),
                (A11yRule::FieldLabel, "textarea")
            ]
        );
    }

    #[test]
    fn a_reference_to_an_id_that_is_not_on_the_page_is_reported() {
        let orphan_label = page([label_for("missing").text("Name")]);
        assert_eq!(page_rules(&orphan_label), [A11yRule::BrokenReference]);

        let described = page([
            p().set_id("hint").text("Eight characters"),
            input_named("password", "p")
                .aria_attr("label", "Password")
                .aria_attr("describedby", "hint rules"),
        ]);
        let issues = audit_document(&described);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].rule, A11yRule::BrokenReference);
        assert!(issues[0].message.contains("rules"), "{}", issues[0].message);
    }

    #[test]
    fn an_id_used_twice_is_reported_when_something_refers_to_it() {
        let twice = page([
            label_for("name").text("Name"),
            input_named("text", "first").set_id("name"),
            input_named("text", "last").set_id("name"),
        ]);
        assert_eq!(page_rules(&twice), [A11yRule::DuplicateId]);

        // Invalid HTML, but nothing reads the id, so nothing is announced wrongly.
        let unreferenced = page([div().set_id("card"), div().set_id("card")]);
        assert_eq!(page_rules(&unreferenced), []);
    }

    #[test]
    fn a_viewport_that_stops_zoom_is_reported() {
        let with_viewport = |content: &str| {
            Document::new(Some("en")).head_children([
                title().text("A page"),
                meta().attr("name", "viewport").attr("content", content),
            ])
        };
        for blocked in [
            "width=device-width, user-scalable=no",
            "width=device-width, USER-SCALABLE = 0",
            "width=device-width, initial-scale=1, maximum-scale=1",
            "width=device-width; maximum-scale=1.5",
            // White space separates two settings as a comma does.
            "width=device-width user-scalable=no",
            "user-scalable=0.5",
            // A browser reads the number a value starts with.
            "width=device-width, maximum-scale=1.0x",
        ] {
            assert_eq!(
                page_rules(&with_viewport(blocked)),
                [A11yRule::ViewportZoom],
                "{blocked}"
            );
        }
        for free in [
            crate::seo::DEFAULT_VIEWPORT,
            "width=device-width, maximum-scale=5",
            "width=device-width, user-scalable=yes",
            // A negative scale is not a scale, and a browser drops it.
            "width=device-width, maximum-scale=-5",
            "width=device-width, maximum-scale=5.0x",
            "width=device-width, user-scalable=1;",
        ] {
            assert_eq!(page_rules(&with_viewport(free)), [], "{free}");
        }
    }

    #[test]
    fn an_empty_heading_is_reported_on_a_page() {
        assert_eq!(
            page_rules(&page([h1(), h2().child(span())])),
            [A11yRule::EmptyHeading, A11yRule::EmptyHeading]
        );
        assert_eq!(
            page_rules(&page([h1().child(image("/logo.png", "RideKeeper"))])),
            []
        );
    }

    #[test]
    fn an_area_of_an_image_map_needs_an_alt_on_a_page() {
        let map = Element::new("map")
            .child(Element::new("area").attr("href", "/north"))
            .child(
                Element::new("area")
                    .attr("href", "/south")
                    .attr("alt", "South"),
            );
        assert_eq!(page_rules(&page([map])), [A11yRule::ImageAlt]);
    }

    #[test]
    fn a_page_audit_includes_the_subtree_rules() {
        let document = page([img().attr("src", "/a.png"), button()]);
        assert_eq!(
            page_rules(&document),
            [A11yRule::ImageAlt, A11yRule::ButtonName]
        );
    }

    #[test]
    fn a_page_built_with_the_helpers_reports_nothing() {
        let document = Document::new(Some("pt-BR"))
            .head_children(crate::seo::SeoBuilder::new("RideKeeper", "Maintenance").build())
            .body_children([
                header().child(nav().child(link_to("/").text("Home"))),
                main_tag()
                    .child(h1().text("Track every service"))
                    .child(image("/hero.png", "A motorcycle"))
                    .child(
                        form()
                            .child(hidden_input("_csrf", "t0ken"))
                            .child(label_for("email").text("E-mail"))
                            .child(input_named("email", "email").set_id("email"))
                            .child(label().text("Plan").child(select_named("plan")))
                            .child(button_typed("submit").text("Send")),
                    ),
            ]);
        assert_eq!(audit_document(&document), Vec::new());
    }

    /// The name rules take raw markup at its word. So do the rules that say something is not on
    /// the page: raw markup may be where it is.
    #[test]
    fn what_raw_markup_may_hold_is_not_reported_as_missing() {
        let section = || Element::new("section").aria_attr("labelledby", "faq");
        let heading = r#"<h2 id="faq">FAQ</h2>"#;

        let in_a_node = page([div().child(Node::raw(heading)), section()]);
        assert_eq!(page_rules(&in_a_node), []);
        // Raw text written as the content of a leaf is raw markup all the same.
        let in_content = page([div().raw_text(heading), section()]);
        assert_eq!(page_rules(&in_content), []);

        let raw_label = page([
            div().child(Node::raw(r#"<label for="q">Search</label>"#)),
            input_named("search", "q").set_id("q"),
        ]);
        assert_eq!(page_rules(&raw_label), []);

        let raw_title =
            Document::new(Some("en")).head_children([Node::raw("<title>A page</title>")]);
        assert_eq!(page_rules(&raw_title), []);

        // Blank raw markup and escaped text hold nothing.
        let nothing_raw = page([div().child(Node::raw(" \n")), p().text(heading), section()]);
        assert_eq!(page_rules(&nothing_raw), [A11yRule::BrokenReference]);
        // A field with no id has nothing a raw label could point at.
        let no_id = page([
            div().child(Node::raw("<label>Name</label>")),
            input_named("text", "n"),
        ]);
        assert_eq!(page_rules(&no_id), [A11yRule::FieldLabel]);
        // And a title is read in the head: raw markup in the body does not title the page.
        let raw_body = Document::new(Some("en")).body_children([Node::raw("<p>Hi</p>")]);
        assert_eq!(page_rules(&raw_body), [A11yRule::PageTitle]);
    }

    /// A `<` in a script or a style sheet starts no element, so it is not markup an id could
    /// be in, and the page keeps its rules.
    #[test]
    fn a_script_is_not_markup_that_may_hold_an_id() {
        let section = || Element::new("section").aria_attr("labelledby", "faq");
        let inline = page([script().raw_text("if (a < b) { go() }"), section()]);
        assert_eq!(page_rules(&inline), [A11yRule::BrokenReference]);
        let as_a_node = page([style().child(Node::raw("a > b, c < d {}")), section()]);
        assert_eq!(page_rules(&as_a_node), [A11yRule::BrokenReference]);

        let head_only = Document::new(Some("en"))
            .head_children([script().raw_text("document.write('<title>x</title>')")]);
        assert_eq!(page_rules(&head_only), [A11yRule::PageTitle]);
    }

    #[test]
    fn id_lists_are_split_where_html_splits_them() {
        // An ideographic space is part of an id, not the end of one.
        let id = "見出し\u{3000}二";
        let wide = page([
            label_for(id).text("Name"),
            input_named("text", "n").set_id(id),
        ]);
        assert_eq!(page_rules(&wide), []);
        let wide_in_a_list = page([
            span().set_id(id).text("Name"),
            Element::new("section").aria_attr("labelledby", id),
        ]);
        assert_eq!(page_rules(&wide_in_a_list), []);

        // `for` holds one id, not a list of them.
        let not_a_list = page([
            label_for("a b").text("Name"),
            input_named("text", "n").set_id("a"),
        ]);
        assert_eq!(
            page_rules(&not_a_list),
            [A11yRule::BrokenReference, A11yRule::FieldLabel]
        );

        // `aria-labelledby` is a list, split at ASCII white space.
        let a_list = page([
            span().set_id("a").text("A"),
            span().set_id("b").text("B"),
            Element::new("section").aria_attr("labelledby", "a\tb"),
        ]);
        assert_eq!(page_rules(&a_list), []);
    }

    #[test]
    fn text_the_browser_never_shows_is_not_a_name() {
        let icon = Element::new("svg")
            .child(style().raw_text(".a{fill:red}"))
            .child(Element::new("path").attr("d", "M0 0"));
        assert_eq!(rules(button().child(icon)), [A11yRule::ButtonName]);
        assert_eq!(
            rules(link_to("/x").child(script().raw_text("track()"))),
            [A11yRule::LinkName]
        );
        assert_eq!(
            rules(button().child(style().child(Node::raw("b{}")))),
            [A11yRule::ButtonName]
        );
        let template = Element::new("template").child(span().text("Close"));
        assert_eq!(rules(button().child(template)), [A11yRule::ButtonName]);
    }

    /// An invalid tag name drops the element and all inside it, and a void element drops its
    /// children. The audit reads the page that is written, not the tree that was built.
    #[test]
    fn what_the_writer_drops_is_not_read() {
        for tag in ["", "a b"] {
            let dropped = Element::new(tag).text("Home");
            assert_eq!(
                link_to("/x").child(dropped.clone()).render(),
                r#"<a href="/x"></a>"#
            );
            assert_eq!(
                rules(link_to("/x").child(dropped)),
                [A11yRule::LinkName],
                "{tag:?}"
            );
        }
        // Nothing inside it is reported either: it is not on the page.
        assert_eq!(
            rules(Element::new("a b").child(img().attr("src", "/a.png"))),
            []
        );

        let label_in_a_void = page([
            img().attr("alt", "").child(label_for("x").text("Name")),
            input_named("text", "n").set_id("x"),
        ]);
        assert_eq!(page_rules(&label_in_a_void), [A11yRule::FieldLabel]);

        let id_in_a_dropped_element = page([
            Element::new("a b").child(span().set_id("hint").text("Eight characters")),
            input_named("password", "p")
                .aria_attr("label", "Password")
                .aria_attr("describedby", "hint"),
        ]);
        assert_eq!(
            page_rules(&id_in_a_dropped_element),
            [A11yRule::BrokenReference]
        );
    }

    #[test]
    fn the_outer_of_two_elements_with_one_id_is_the_first() {
        let nested = page([
            label_for("x").text("Name"),
            div()
                .set_id("x")
                .child(input_named("text", "n").set_id("x")),
        ]);
        let issues = audit_document(&nested);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(
            (issues[0].rule, issues[0].tag.as_str()),
            (A11yRule::DuplicateId, "input")
        );
    }

    #[test]
    fn an_id_on_the_html_element_is_on_the_page() {
        let section = || Element::new("section").aria_attr("labelledby", "doc");
        assert_eq!(page_rules(&page([section()]).html_attr("id", "doc")), []);
        assert_eq!(page_rules(&page([section()])), [A11yRule::BrokenReference]);
        // It counts as the first element with that id.
        let twice = page([section(), div().set_id("doc")]).html_attr("id", "doc");
        assert_eq!(page_rules(&twice), [A11yRule::DuplicateId]);
    }

    #[test]
    fn a_label_that_points_elsewhere_does_not_label_what_it_wraps() {
        let wrapped = label_for("other")
            .text("Name")
            .child(input_named("text", "name"));
        assert_eq!(rules(wrapped), [A11yRule::FieldLabel]);

        // An empty `for` points nowhere, and it is the field that is reported, once.
        let empty = label_for("")
            .text("Name")
            .child(input_named("text", "name"));
        assert_eq!(page_rules(&page([empty])), [A11yRule::FieldLabel]);
    }

    /// What fills a `<slot>` comes from the page that uses the component.
    #[test]
    fn a_slot_is_taken_at_its_word() {
        assert_eq!(rules(button().child(Element::new("slot"))), []);
    }

    #[test]
    fn what_is_hidden_from_assistive_technology_needs_no_name() {
        // A second link to the same place, out of the accessibility tree and of the tab order.
        let duplicate = || {
            link_to("/p")
                .attr("tabindex", "-1")
                .child(image("/p.jpg", ""))
        };
        assert_eq!(rules(duplicate().aria_attr("hidden", "true")), []);
        let carousel_clone = div()
            .aria_attr("hidden", "true")
            .child(div().child(duplicate()).child(button()));
        assert_eq!(rules(carousel_clone), []);
        assert_eq!(
            page_rules(&page([div().aria_attr("hidden", "true").child(h2())])),
            []
        );

        // After the hidden part the rules are back.
        let after = div()
            .child(span().aria_attr("hidden", "true"))
            .child(button());
        assert_eq!(rules(after), [A11yRule::ButtonName]);
        assert_eq!(rules(duplicate()), [A11yRule::LinkName]);
        // An image keeps needing its alt attribute, whoever reads the page.
        let image_inside = div()
            .aria_attr("hidden", "true")
            .child(img().attr("src", "/a.png"));
        assert_eq!(rules(image_inside), [A11yRule::ImageAlt]);
    }

    fn hide(element: Element) -> Element {
        element.aria_attr("hidden", "true")
    }

    /// The keyboard stops on it and a screen reader says nothing.
    #[test]
    fn what_takes_focus_is_not_to_be_hidden_from_assistive_technology() {
        for focusable in [
            link_to("/p").text("Next"),
            button().text("Close"),
            input_named("text", "q").aria_attr("label", "Search"),
            select_named("plan").aria_attr("label", "Plan"),
            textarea_named("bio").aria_attr("label", "Bio"),
            div().attr("tabindex", "0").text("Card"),
            div().attr("TABINDEX", " 2 ").text("Card"),
            // An integer is read as HTML reads one: what follows the digits is ignored.
            div().attr("tabindex", "3px").text("Card"),
            link_to("/p").attr("tabindex", "-0").text("Next"),
            div().attr("tabindex", "+1").text("Card"),
            // `disabled` means something on a control and nothing on a link.
            link_to("/p").bool_attr("disabled").text("Next"),
            Element::new("area").attr("href", "/p").attr("alt", "Map"),
        ] {
            let document = page([hide(focusable.clone())]);
            assert_eq!(
                page_rules(&document),
                [A11yRule::HiddenFocus],
                "{}",
                focusable.render()
            );
        }
        let issues = audit_document(&page([hide(link_to("/p").text("Next"))]));
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].tag, "a");

        // Where nothing is hidden, nothing is asked.
        let shown = page([
            button().aria_attr("hidden", "false").text("Close"),
            link_to("/p").text("Next"),
        ]);
        assert_eq!(page_rules(&shown), []);
        // A subtree audit keeps its five rules.
        assert_eq!(rules(hide(button().text("Close"))), []);
    }

    /// Out of the tab order, disabled, not shown, or never focusable: nothing to land on.
    #[test]
    fn what_the_keyboard_cannot_reach_may_be_hidden_from_assistive_technology() {
        for unreachable in [
            link_to("/p").attr("tabindex", "-1").text("Next"),
            link_to("/p").attr("tabindex", "-1px").text("Next"),
            button().bool_attr("disabled").text("Close"),
            button()
                .bool_attr("disabled")
                .attr("tabindex", "0")
                .text("Close"),
            button().bool_attr("hidden").text("Close"),
            button().bool_attr("inert").text("Close"),
            hidden_input("_csrf", "t0ken"),
            hidden_input("_csrf", "t0ken").attr("tabindex", "0"),
            a().text("Not a link"),
            span().text("Text"),
            div().attr("tabindex", "-1").text("Card"),
            div().attr("tabindex", "soon").text("Card"),
            // Too large for the attribute's type is no number: the reading that reports less.
            div().attr("tabindex", "99999999999999999999").text("Card"),
            div().attr("tabindex", "-").text("Card"),
            Element::new("fieldset")
                .bool_attr("disabled")
                .attr("tabindex", "0"),
        ] {
            let document = page([hide(unreachable.clone())]);
            assert_eq!(page_rules(&document), [], "{}", unreachable.render());
        }
        // The part of the page it is in cannot be reached at all.
        for closed in ["hidden", "inert", "INERT"] {
            let document = page([div()
                .bool_attr(closed)
                .child(div().child(hide(button().text("Close"))))]);
            assert_eq!(page_rules(&document), [], "{closed}");
        }
        // `<html>` is around everything.
        let inert_page = page([hide(button().text("Close"))]).html_attr("inert", "");
        assert_eq!(page_rules(&inert_page), []);
        let hidden_page = page([hide(button().text("Close"))]).html_attr("aria-hidden", "true");
        assert_eq!(page_rules(&hidden_page), []);
        // A disabled fieldset disables its controls, and only those.
        let disabled = |inside: Element| {
            page([Element::new("fieldset")
                .bool_attr("disabled")
                .child(hide(inside))])
        };
        assert_eq!(page_rules(&disabled(button().text("Close"))), []);
        assert_eq!(
            page_rules(&disabled(
                input_named("text", "q").aria_attr("label", "Search")
            )),
            []
        );
        assert_eq!(
            page_rules(&disabled(link_to("/p").text("Next"))),
            [A11yRule::HiddenFocus]
        );
        let after_fieldset = page([
            Element::new("fieldset").bool_attr("disabled").text("Plan"),
            hide(button().text("Close")),
        ]);
        assert_eq!(page_rules(&after_fieldset), [A11yRule::HiddenFocus]);
        // The closed part ends where its element does.
        let after = page([
            div().bool_attr("inert").text("Menu"),
            hide(button().text("Close")),
        ]);
        assert_eq!(page_rules(&after), [A11yRule::HiddenFocus]);
    }

    /// That is usually a closed dialog or menu the style sheet takes out of the page, and the
    /// tree does not show a style sheet.
    #[test]
    fn what_is_under_a_hidden_element_is_not_asked_whether_it_takes_focus() {
        // One in there that says it again is in the same closed part.
        let dialog = page([div()
            .aria_attr("hidden", "true")
            .child(button().text("Close"))
            .child(link_to("/p").text("Next"))
            .child(hide(button().text("Back")))]);
        assert_eq!(page_rules(&dialog), []);
        let after = page([
            div().aria_attr("hidden", "true").text("Menu"),
            hide(button().text("Close")),
        ]);
        assert_eq!(page_rules(&after), [A11yRule::HiddenFocus]);
        // What a template holds is what a script will put on the page.
        let template = page([Element::new("template").child(hide(button().text("Close")))]);
        assert_eq!(page_rules(&template), [A11yRule::HiddenFocus]);
    }

    #[test]
    fn a_title_inside_names_what_is_around_it() {
        let icon = |title: &str| Element::new("i").attr("title", title);
        assert_eq!(rules(button().child(icon("Close"))), []);
        assert_eq!(rules(button().child(icon(" "))), [A11yRule::ButtonName]);
        assert_eq!(
            rules(button().child(icon("Close").aria_attr("hidden", "true"))),
            [A11yRule::ButtonName]
        );
    }

    #[test]
    fn only_a_label_labels_a_field() {
        let field = || input_named("email", "email").set_id("email");

        // `for` on anything but a label is another attribute: what an `<output>` shows.
        let output = Element::new("output").attr("for", "email");
        assert_eq!(page_rules(&page([output, field()])), [A11yRule::FieldLabel]);
        let nowhere = Element::new("output").attr("for", "nowhere");
        assert_eq!(page_rules(&page([nowhere])), []);

        // A description that names the field's id is not its label.
        let described = p().aria_attr("describedby", "email").text("See the field");
        assert_eq!(
            page_rules(&page([described, field()])),
            [A11yRule::FieldLabel]
        );
    }

    #[test]
    fn a_rule_is_read_back_from_its_name() {
        let all = [
            A11yRule::ImageAlt,
            A11yRule::ButtonName,
            A11yRule::LinkName,
            A11yRule::FrameTitle,
            A11yRule::FieldLabel,
            A11yRule::PageLanguage,
            A11yRule::PageTitle,
            A11yRule::ViewportZoom,
            A11yRule::DuplicateId,
            A11yRule::BrokenReference,
            A11yRule::EmptyHeading,
            A11yRule::HiddenFocus,
        ];
        for rule in all {
            assert_eq!(rule.as_str().parse(), Ok(rule));
        }
        let error = "Image-Alt".parse::<A11yRule>().unwrap_err();
        assert_eq!(
            error.to_string(),
            "\"Image-Alt\" is not an accessibility rule (image-alt, link-name, …)"
        );
    }

    #[test]
    fn a_role_is_accepted_where_a_role_is_set() {
        assert_eq!(
            nav().set_role(Role::Navigation).render(),
            r#"<nav role="navigation"></nav>"#
        );
        assert_eq!(Role::Custom("tooltip".into()).to_string(), "tooltip");
    }

    #[test]
    fn roles_render_their_attribute_value() {
        assert_eq!(Role::Navigation.as_str(), "navigation");
        assert_eq!(Role::Custom("tooltip".into()).as_str(), "tooltip");
    }
}
