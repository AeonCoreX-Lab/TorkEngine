//! Screen-reader accessibility tree model + AccessKit bridge.
//!
//! The UI layer (editor docks, game HUD/menus) describes itself
//! as an [`A11yTree`] of [`A11yNode`]s — role, label, value,
//! bounds, children — independent of any platform API. With the
//! optional `accesskit` feature (AccessKit, MIT OR Apache-2.0)
//! the tree converts to a real `accesskit::TreeUpdate` that a
//! platform adapter (accesskit_winit / accesskit_unix /
//! accesskit_windows / accesskit_macos) can hand to the OS
//! accessibility stack, and incoming `accesskit::ActionRequest`s
//! map back to [`A11yAction`]s the UI can execute.
//!
//! Without the feature the model, validation and action types
//! still work (zero dependencies); only the platform conversion
//! is compiled out. The feature is never a default: budget
//! phone builds that ship no screen-reader bridge pay nothing.

use std::collections::HashSet;
use std::fmt;

/// Widget role, mirroring the AccessKit/ARIA vocabulary the
/// engine UI actually uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yRole {
    Window,
    Pane,
    Group,
    Button,
    DefaultButton,
    CheckBox,
    RadioButton,
    Switch,
    Slider,
    SpinButton,
    TextInput,
    Label,
    Heading,
    List,
    ListItem,
    Menu,
    MenuItem,
    Dialog,
    AlertDialog,
    Image,
    Link,
    ProgressIndicator,
    Tab,
    TabList,
    TabPanel,
    Toolbar,
    Status,
}

impl A11yRole {
    /// Roles a screen reader can activate with a click/tap action.
    pub fn is_activatable(self) -> bool {
        matches!(
            self,
            A11yRole::Button
                | A11yRole::DefaultButton
                | A11yRole::CheckBox
                | A11yRole::RadioButton
                | A11yRole::Switch
                | A11yRole::MenuItem
                | A11yRole::Link
                | A11yRole::Tab
                | A11yRole::ListItem
        )
    }

    /// Roles carrying a numeric value (slider, progress, spin).
    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            A11yRole::Slider | A11yRole::SpinButton | A11yRole::ProgressIndicator
        )
    }
}

/// One node of the accessibility tree. `id` must be unique in
/// the tree and stable across frames for the same widget, so
/// screen readers can track focus and changes.
#[derive(Clone, Debug, PartialEq)]
pub struct A11yNode {
    pub id: u64,
    pub role: A11yRole,
    pub label: String,
    /// Numeric value for slider/progress/spin roles.
    pub value: Option<f64>,
    pub min_value: Option<f64>,
    pub max_value: Option<f64>,
    /// Checked state for checkbox/radio/switch roles.
    pub toggled: Option<bool>,
    /// Bounds in window coordinates: [x0, y0, x1, y1].
    pub bounds: Option<[f64; 4]>,
    pub disabled: bool,
    pub children: Vec<A11yNode>,
}

impl A11yNode {
    pub fn new(id: u64, role: A11yRole, label: impl Into<String>) -> Self {
        Self {
            id,
            role,
            label: label.into(),
            value: None,
            min_value: None,
            max_value: None,
            toggled: None,
            bounds: None,
            disabled: false,
            children: Vec::new(),
        }
    }

    pub fn with_bounds(mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        self.bounds = Some([x0, y0, x1, y1]);
        self
    }

    pub fn with_value(mut self, value: f64, min: f64, max: f64) -> Self {
        self.value = Some(value);
        self.min_value = Some(min);
        self.max_value = Some(max);
        self
    }

    pub fn with_toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn child(mut self, child: A11yNode) -> Self {
        self.children.push(child);
        self
    }

    fn find(&self, id: u64) -> Option<&A11yNode> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    fn count(&self) -> usize {
        1 + self.children.iter().map(A11yNode::count).sum::<usize>()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum A11yError {
    DuplicateId(u64),
    FocusNotInTree(u64),
    InvalidBounds(u64),
    ValueOutOfRange(u64),
    EmptyLabel(u64),
}

impl fmt::Display for A11yError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            A11yError::DuplicateId(id) => write!(f, "duplicate accessibility node id {id}"),
            A11yError::FocusNotInTree(id) => write!(f, "focus node {id} is not in the tree"),
            A11yError::InvalidBounds(id) => write!(f, "node {id} has invalid bounds"),
            A11yError::ValueOutOfRange(id) => write!(f, "node {id} value outside min/max"),
            A11yError::EmptyLabel(id) => write!(f, "interactive node {id} has an empty label"),
        }
    }
}

impl std::error::Error for A11yError {}

/// A whole accessibility tree plus the focused node id
/// (the root id when nothing specific has keyboard focus,
/// matching AccessKit's convention).
#[derive(Clone, Debug, PartialEq)]
pub struct A11yTree {
    pub root: A11yNode,
    pub focus: u64,
}

impl A11yTree {
    pub fn new(root: A11yNode) -> Self {
        let focus = root.id;
        Self { root, focus }
    }

    pub fn with_focus(mut self, focus: u64) -> Self {
        self.focus = focus;
        self
    }

    pub fn node_count(&self) -> usize {
        self.root.count()
    }

    pub fn find(&self, id: u64) -> Option<&A11yNode> {
        self.root.find(id)
    }

    /// Structural validation a platform adapter relies on:
    /// unique ids, focus present, finite ordered bounds,
    /// numeric values inside their range, and a spoken label
    /// on every activatable node (an unlabelled button is
    /// unusable with a screen reader).
    pub fn validate(&self) -> Result<(), A11yError> {
        fn walk(node: &A11yNode, seen: &mut HashSet<u64>) -> Result<(), A11yError> {
            if !seen.insert(node.id) {
                return Err(A11yError::DuplicateId(node.id));
            }
            if node.role.is_activatable() && node.label.trim().is_empty() {
                return Err(A11yError::EmptyLabel(node.id));
            }
            if let Some([x0, y0, x1, y1]) = node.bounds {
                let finite = [x0, y0, x1, y1].iter().all(|v| v.is_finite());
                if !finite || x1 < x0 || y1 < y0 {
                    return Err(A11yError::InvalidBounds(node.id));
                }
            }
            if let Some(v) = node.value {
                if !v.is_finite()
                    || node.min_value.is_some_and(|min| v < min)
                    || node.max_value.is_some_and(|max| v > max)
                {
                    return Err(A11yError::ValueOutOfRange(node.id));
                }
            }
            for child in &node.children {
                walk(child, seen)?;
            }
            Ok(())
        }
        walk(&self.root, &mut HashSet::new())?;
        if self.find(self.focus).is_none() {
            return Err(A11yError::FocusNotInTree(self.focus));
        }
        Ok(())
    }
}

/// An action a screen reader asked the UI to perform.
#[derive(Clone, Debug, PartialEq)]
pub enum A11yAction {
    Click { node: u64 },
    Focus { node: u64 },
    Increment { node: u64 },
    Decrement { node: u64 },
    SetValue { node: u64, value: String },
}

#[cfg(feature = "accesskit")]
mod bridge {
    use super::{A11yAction, A11yNode, A11yRole, A11yTree};
    use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Rect, Role, TreeId, TreeInfo, TreeUpdate, Toggled};

    fn role(role: A11yRole) -> Role {
        match role {
            A11yRole::Window => Role::Window,
            A11yRole::Pane => Role::Pane,
            A11yRole::Group => Role::Group,
            A11yRole::Button => Role::Button,
            A11yRole::DefaultButton => Role::DefaultButton,
            A11yRole::CheckBox => Role::CheckBox,
            A11yRole::RadioButton => Role::RadioButton,
            A11yRole::Switch => Role::Switch,
            A11yRole::Slider => Role::Slider,
            A11yRole::SpinButton => Role::SpinButton,
            A11yRole::TextInput => Role::TextInput,
            A11yRole::Label => Role::Label,
            A11yRole::Heading => Role::Heading,
            A11yRole::List => Role::List,
            A11yRole::ListItem => Role::ListItem,
            A11yRole::Menu => Role::Menu,
            A11yRole::MenuItem => Role::MenuItem,
            A11yRole::Dialog => Role::Dialog,
            A11yRole::AlertDialog => Role::AlertDialog,
            A11yRole::Image => Role::Image,
            A11yRole::Link => Role::Link,
            A11yRole::ProgressIndicator => Role::ProgressIndicator,
            A11yRole::Tab => Role::Tab,
            A11yRole::TabList => Role::TabList,
            A11yRole::TabPanel => Role::TabPanel,
            A11yRole::Toolbar => Role::Toolbar,
            A11yRole::Status => Role::Status,
        }
    }

    fn convert(node: &A11yNode, out: &mut Vec<(NodeId, Node)>) {
        let mut n = Node::new(role(node.role));
        if !node.label.is_empty() {
            n.set_label(node.label.clone());
        }
        if let Some([x0, y0, x1, y1]) = node.bounds {
            n.set_bounds(Rect { x0, y0, x1, y1 });
        }
        if let Some(v) = node.value {
            n.set_numeric_value(v);
        }
        if let Some(min) = node.min_value {
            n.set_min_numeric_value(min);
        }
        if let Some(max) = node.max_value {
            n.set_max_numeric_value(max);
        }
        if let Some(t) = node.toggled {
            n.set_toggled(if t { Toggled::True } else { Toggled::False });
        }
        if node.disabled {
            n.set_disabled();
        }
        if node.role.is_activatable() && !node.disabled {
            n.add_action(Action::Click);
            n.add_action(Action::Focus);
        }
        if node.role.is_numeric() && !node.disabled {
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
            n.add_action(Action::SetValue);
        }
        n.set_children(
            node.children
                .iter()
                .map(|c| NodeId(c.id))
                .collect::<Vec<_>>(),
        );
        out.push((NodeId(node.id), n));
        for child in &node.children {
            convert(child, out);
        }
    }

    impl A11yTree {
        /// Full-tree AccessKit update (initial tree or a frame
        /// where everything may have changed). Callers should
        /// `validate()` first; conversion itself is total.
        pub fn to_tree_update(&self) -> TreeUpdate {
            let mut nodes = Vec::with_capacity(self.node_count());
            convert(&self.root, &mut nodes);
            let mut tree = TreeInfo::new(NodeId(self.root.id));
            tree.toolkit_name = Some("TorkEngine".to_string());
            tree.toolkit_version = Some(env!("CARGO_PKG_VERSION").to_string());
            TreeUpdate {
                nodes,
                tree: Some(tree),
                tree_id: TreeId::ROOT,
                focus: NodeId(self.focus),
            }
        }
    }

    /// Map a platform action request back to an engine action.
    /// Returns `None` for actions the engine UI does not handle
    /// (scroll, tooltip, custom actions, …).
    pub fn action_from_request(request: &ActionRequest) -> Option<A11yAction> {
        let node = request.target_node.0;
        match request.action {
            Action::Click => Some(A11yAction::Click { node }),
            Action::Focus => Some(A11yAction::Focus { node }),
            Action::Increment => Some(A11yAction::Increment { node }),
            Action::Decrement => Some(A11yAction::Decrement { node }),
            Action::SetValue => match &request.data {
                Some(ActionData::Value(v)) => Some(A11yAction::SetValue {
                    node,
                    value: v.to_string(),
                }),
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(feature = "accesskit")]
pub use bridge::action_from_request;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tree() -> A11yTree {
        let root = A11yNode::new(1, A11yRole::Window, "TorkEngine")
            .with_bounds(0.0, 0.0, 1280.0, 720.0)
            .child(
                A11yNode::new(2, A11yRole::Button, "Play")
                    .with_bounds(10.0, 10.0, 110.0, 50.0),
            )
            .child(
                A11yNode::new(3, A11yRole::Slider, "Music volume")
                    .with_value(0.8, 0.0, 1.0)
                    .with_bounds(10.0, 60.0, 210.0, 80.0),
            )
            .child(A11yNode::new(4, A11yRole::CheckBox, "Subtitles").with_toggled(true));
        A11yTree::new(root).with_focus(2)
    }

    #[test]
    fn valid_tree_passes_validation() {
        let tree = sample_tree();
        assert_eq!(tree.node_count(), 4);
        assert!(tree.validate().is_ok());
        assert_eq!(tree.find(3).unwrap().label, "Music volume");
    }

    #[test]
    fn validation_catches_structural_errors() {
        let dup = A11yTree::new(
            A11yNode::new(1, A11yRole::Window, "W")
                .child(A11yNode::new(1, A11yRole::Label, "x")),
        );
        assert_eq!(dup.validate(), Err(A11yError::DuplicateId(1)));

        let bad_focus = sample_tree().with_focus(99);
        assert_eq!(bad_focus.validate(), Err(A11yError::FocusNotInTree(99)));

        let unlabelled = A11yTree::new(
            A11yNode::new(1, A11yRole::Window, "W")
                .child(A11yNode::new(2, A11yRole::Button, "  ")),
        );
        assert_eq!(unlabelled.validate(), Err(A11yError::EmptyLabel(2)));

        let bad_bounds = A11yTree::new(
            A11yNode::new(1, A11yRole::Window, "W").with_bounds(10.0, 0.0, 5.0, 10.0),
        );
        assert_eq!(bad_bounds.validate(), Err(A11yError::InvalidBounds(1)));

        let bad_value = A11yTree::new(
            A11yNode::new(1, A11yRole::Window, "W")
                .child(A11yNode::new(2, A11yRole::Slider, "V").with_value(2.0, 0.0, 1.0)),
        );
        assert_eq!(bad_value.validate(), Err(A11yError::ValueOutOfRange(2)));
    }

    #[cfg(feature = "accesskit")]
    #[test]
    fn accesskit_tree_update_round_trip() {
        use accesskit::{Action, NodeId, Role, TreeId};
        let tree = sample_tree();
        tree.validate().unwrap();
        let update = tree.to_tree_update();
        assert_eq!(update.tree_id, TreeId::ROOT);
        assert_eq!(update.focus, NodeId(2));
        assert_eq!(update.nodes.len(), 4);
        let info = update.tree.expect("tree info present");
        assert_eq!(info.root, NodeId(1));
        assert_eq!(info.toolkit_name.as_deref(), Some("TorkEngine"));

        let by_id = |id: u64| {
            update
                .nodes
                .iter()
                .find(|(n, _)| *n == NodeId(id))
                .map(|(_, node)| node)
                .unwrap()
        };
        let play = by_id(2);
        assert_eq!(play.role(), Role::Button);
        assert_eq!(play.label(), Some("Play"));
        assert!(play.supports_action(Action::Click));
        let bounds = play.bounds().expect("bounds set");
        assert_eq!((bounds.x0, bounds.y0, bounds.x1, bounds.y1), (10.0, 10.0, 110.0, 50.0));

        let slider = by_id(3);
        assert_eq!(slider.role(), Role::Slider);
        assert_eq!(slider.numeric_value(), Some(0.8));
        assert_eq!(slider.min_numeric_value(), Some(0.0));
        assert_eq!(slider.max_numeric_value(), Some(1.0));
        assert!(slider.supports_action(Action::Increment));

        let root = by_id(1);
        assert_eq!(root.children(), &[NodeId(2), NodeId(3), NodeId(4)]);
    }

    #[cfg(feature = "accesskit")]
    #[test]
    fn accesskit_action_requests_map_back() {
        use accesskit::{Action, ActionData, ActionRequest, NodeId, TreeId};
        let click = ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: NodeId(2),
            data: None,
        };
        assert_eq!(action_from_request(&click), Some(A11yAction::Click { node: 2 }));

        let set = ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: NodeId(3),
            data: Some(ActionData::Value("0.5".into())),
        };
        assert_eq!(
            action_from_request(&set),
            Some(A11yAction::SetValue { node: 3, value: "0.5".to_string() })
        );

        let unhandled = ActionRequest {
            action: Action::Blur,
            target_tree: TreeId::ROOT,
            target_node: NodeId(2),
            data: None,
        };
        assert_eq!(action_from_request(&unhandled), None);
    }
}
