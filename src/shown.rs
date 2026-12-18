//! The processes shown and their order: the selected processes as a list, or as a tree under the processes that
//! started them.

use std::cmp::Ordering;
use std::ops::Range;

use crate::owners::{Owner, Owners};
use crate::processes::{Process, ProcessKey, ProcessTable, SortKey};

/// The end of a list of children.
const END: u32 = u32::MAX;

/// How the processes shown are arranged.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Arrangement {
	/// A plain list, the busiest first.
	#[default]
	List,
	/// Processes under the processes that started them, children in order.
	Tree,
}

impl Arrangement {
	/// The arrangement the tree key switches to.
	pub fn other(self) -> Self {
		match self {
			Self::List => Self::Tree,
			Self::Tree => Self::List,
		}
	}

	/// What the key help calls the arrangement.
	pub fn name(self) -> &'static str {
		match self {
			Self::List => "List",
			Self::Tree => "Tree",
		}
	}
}

/// Which processes are shown, and in which order and arrangement.
#[derive(Clone, Copy, Debug)]
pub struct Selection<'a> {
	pub sort: SortKey,
	pub arrangement: Arrangement,
	/// Text the name must contain, in any case.
	pub name: &'a str,
	/// The owner the processes must have; `None` for all.
	pub owner: Option<Owner>,
}

/// Where a shown process lies in the tree: how deep, and whether more processes follow it and its ancestors under
/// their parents, which decides the lines drawn before its name. A process of the plain list is a root.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Branch {
	pub depth: u32,
	/// Bit `n` is set when the ancestor at depth `n` has siblings after it, so a line runs down past its children.
	pub continuing: u64,
	/// Whether no sibling follows the process.
	pub last: bool,
}

impl Branch {
	/// Whether the line of the ancestor at the depth runs on past the process, to siblings of that ancestor below.
	pub fn continues_at(self, depth: u32) -> bool {
		self.continuing.checked_shr(depth).unwrap_or(0) & 1 == 1
	}
}

/// The lines that run on past the children of a process at the depth that has siblings below.
fn continuing_past(continuing: u64, depth: u32) -> u64 {
	continuing | 1u64.checked_shl(depth).unwrap_or(0)
}

/// A shown process: its index in the sample and its place in the tree.
#[derive(Clone, Copy)]
struct Row {
	index: u32,
	branch: Branch,
}

/// The processes shown, rebuilt for each frame in buffers kept from frame to frame.
#[derive(Default)]
pub struct ShownProcesses {
	rows: Vec<Row>,
	/// Indices of processes in the order of the sort key, from which the rows are made.
	ordered: Vec<u32>,
	tree: Tree,
	/// The text names must contain, in lower case.
	name: Vec<char>,
}

impl ShownProcesses {
	/// Shows the selected processes in order: as a list, or as a tree of the selected processes and their ancestors.
	pub fn arrange(&mut self, table: &ProcessTable, owners: &Owners, selection: Selection) {
		self.name.clear();
		self.name
			.extend(selection.name.chars().flat_map(char::to_lowercase));
		let criteria = Criteria {
			table,
			owners,
			owner: selection.owner,
			name: &self.name,
		};
		let all = 0..table.all().len() as u32;
		self.ordered.clear();
		self.rows.clear();
		match selection.arrangement {
			Arrangement::List => {
				self.ordered
					.extend(all.filter(|&index| criteria.passes(index)));
				sort_indices(&mut self.ordered, &in_order_of(table, selection.sort));
				self.rows.extend(self.ordered.iter().map(|&index| Row {
					index,
					branch: Branch::default(),
				}));
			}
			Arrangement::Tree => {
				self.ordered.extend(all);
				sort_indices(&mut self.ordered, &in_order_of(table, selection.sort));
				self.tree.arrange(&mut self.rows, &self.ordered, &criteria);
			}
		}
	}

	/// Number of processes shown, of all in the list or the tree, not only of those that fit.
	pub fn count(&self) -> usize {
		self.rows.len()
	}

	/// The processes shown in the range of rows, as far as there are any, with their places in the tree.
	pub fn window<'a>(
		&'a self,
		table: &'a ProcessTable,
		rows: Range<usize>,
	) -> impl Iterator<Item = (&'a Process, Branch)> {
		self.rows
			.iter()
			.skip(rows.start)
			.take(rows.len())
			.map(|row| (table.at(row.index), row.branch))
	}

	/// The processes shown in the range of rows, as far as there are any.
	pub fn keys<'a>(
		&'a self,
		table: &'a ProcessTable,
		rows: Range<usize>,
	) -> impl Iterator<Item = ProcessKey> + 'a {
		self.window(table, rows).map(|(process, _)| process.key)
	}

	/// The process shown in the row; `None` past the last.
	pub fn key_at(&self, table: &ProcessTable, position: usize) -> Option<ProcessKey> {
		let row = self.rows.get(position)?;
		Some(table.at(row.index).key)
	}

	/// The row the process is shown in; `None` when it is not shown.
	pub fn position_of(&self, table: &ProcessTable, key: ProcessKey) -> Option<usize> {
		self.rows
			.iter()
			.position(|row| table.at(row.index).key == key)
	}
}

/// What decides whether a process is shown.
struct Criteria<'a> {
	table: &'a ProcessTable,
	owners: &'a Owners,
	owner: Option<Owner>,
	/// In lower case.
	name: &'a [char],
}

impl Criteria<'_> {
	fn passes(&self, index: u32) -> bool {
		let process = self.table.at(index);
		self.owner
			.is_none_or(|owner| self.owners.of(process.key) == owner)
			&& contains(
				self.table.name(process).flat_map(char::to_lowercase),
				self.name,
			)
	}
}

/// The processes as a tree: for each process its first child and next sibling, both in the order of the sort key,
/// with the roots as the children of an extra node after the processes.
#[derive(Default)]
struct Tree {
	first_child: Vec<u32>,
	next_sibling: Vec<u32>,
	/// Whether the process or one of its descendants passes the criteria.
	kept: Vec<bool>,
}

impl Tree {
	/// Puts the rows of the tree in place: the processes that pass the criteria and their ancestors, each followed by
	/// its children, in the given order.
	fn arrange(&mut self, rows: &mut Vec<Row>, ordered: &[u32], criteria: &Criteria) {
		let table = criteria.table;
		let count = table.all().len();
		self.link(table, ordered);
		self.kept.clear();
		self.kept
			.extend((0..count as u32).map(|index| criteria.passes(index)));
		self.keep_ancestors(table);
		self.add_rows(rows, self.first_child[count], 0, 0);
	}

	/// Links each process, in `ordered`, to its parent and siblings, the processes without a running parent to the
	/// extra root node.
	fn link(&mut self, table: &ProcessTable, ordered: &[u32]) {
		let root = table.all().len();
		self.first_child.clear();
		self.first_child.resize(root + 1, END);
		self.next_sibling.clear();
		self.next_sibling.resize(root, END);
		// Children are put in front of their siblings, so going through the processes from the last makes the first
		// child the first in order.
		for &index in ordered.iter().rev() {
			let parent = table.parent(index).map_or(root, |parent| parent as usize);
			self.next_sibling[index as usize] = self.first_child[parent];
			self.first_child[parent] = index;
		}
	}

	/// Keeps the ancestors of every kept process too, so it shows where it belongs.
	fn keep_ancestors(&mut self, table: &ProcessTable) {
		for index in 0..self.kept.len() as u32 {
			if self.kept[index as usize] {
				let mut ancestor = table.parent(index);
				while let Some(parent) = ancestor.filter(|&parent| !self.kept[parent as usize]) {
					self.kept[parent as usize] = true;
					ancestor = table.parent(parent);
				}
			}
		}
	}

	/// The first kept process from `index` on along its siblings.
	fn next_kept(&self, mut index: u32) -> u32 {
		while index != END && !self.kept[index as usize] {
			index = self.next_sibling[index as usize];
		}
		index
	}

	/// Adds the kept processes from `first` on along the siblings, each followed by its descendants.
	fn add_rows(&self, rows: &mut Vec<Row>, first: u32, depth: u32, continuing: u64) {
		let mut index = self.next_kept(first);
		while index != END {
			let next = self.next_kept(self.next_sibling[index as usize]);
			let last = next == END;
			rows.push(Row {
				index,
				branch: Branch {
					depth,
					continuing,
					last,
				},
			});
			let below = if last {
				continuing
			} else {
				continuing_past(continuing, depth)
			};
			self.add_rows(rows, self.first_child[index as usize], depth + 1, below);
			index = next;
		}
	}
}

/// Order of the key over indices of the processes; processes that tie keep the order of their ids, so equal rows do
/// not swap places from frame to frame.
fn in_order_of(table: &ProcessTable, key: SortKey) -> impl Fn(u32, u32) -> Ordering {
	let order = key.order();
	move |a, b| {
		let (a, b) = (table.at(a), table.at(b));
		order(a, b).then(a.key.id.cmp(&b.key.id))
	}
}

/// Sorts indices of processes; one function for every order, so the sort is compiled once.
fn sort_indices(indices: &mut [u32], compare: &dyn Fn(u32, u32) -> Ordering) {
	indices.sort_unstable_by(|&a, &b| compare(a, b));
}

fn contains(text: impl Iterator<Item = char> + Clone, part: &[char]) -> bool {
	let mut text = text;
	loop {
		if text.clone().take(part.len()).eq(part.iter().copied()) {
			return true;
		}
		if text.next().is_none() {
			return false;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sampled() -> ProcessTable {
		let mut table = ProcessTable::default();
		table.sample(0.0).unwrap();
		table
	}

	fn owners_of(table: &ProcessTable) -> Owners {
		let mut owners = Owners::new().unwrap();
		owners.learn(table.all().iter().map(|process| process.key));
		owners
	}

	fn named(name: &str) -> Selection<'_> {
		Selection {
			sort: SortKey::Cpu,
			arrangement: Arrangement::List,
			name,
			owner: None,
		}
	}

	fn tree_named(name: &str) -> Selection<'_> {
		Selection {
			arrangement: Arrangement::Tree,
			..named(name)
		}
	}

	fn shown<'a>(shown: &'a ShownProcesses, table: &'a ProcessTable) -> Vec<(&'a Process, Branch)> {
		shown.window(table, 0..usize::MAX).collect()
	}

	#[test]
	fn tree_shows_every_process_once_right_under_its_parent() {
		let table = sampled();
		let mut tree = ShownProcesses::default();

		tree.arrange(&table, &owners_of(&table), tree_named(""));

		let rows = shown(&tree, &table);
		assert_eq!(rows.len(), table.all().len());
		for (position, &(process, branch)) in rows.iter().enumerate() {
			if branch.depth > 0 {
				let (parent, _) = rows[..position]
					.iter()
					.rev()
					.find(|(_, above)| above.depth == branch.depth - 1)
					.unwrap();
				let index = table
					.all()
					.iter()
					.position(|other| other.key == process.key);
				let parent_index = table.parent(index.unwrap() as u32).unwrap();
				assert_eq!(parent.key, table.all()[parent_index as usize].key);
			}
		}
	}

	#[test]
	fn filtered_tree_keeps_the_ancestors_of_what_passes() {
		let table = sampled();
		let mut tree = ShownProcesses::default();

		tree.arrange(&table, &owners_of(&table), tree_named("CTOP"));

		let rows = shown(&tree, &table);
		let own = rows
			.iter()
			.position(|(process, _)| process.key.id == std::process::id())
			.unwrap();
		assert!(rows[own].1.depth > 0);
		assert_eq!(rows[0].1.depth, 0);
	}

	#[test]
	fn list_shows_only_names_that_contain_the_filter_in_any_case() {
		let table = sampled();
		let mut list = ShownProcesses::default();

		list.arrange(&table, &owners_of(&table), named("CTOP"));

		let names: Vec<String> = shown(&list, &table)
			.iter()
			.map(|(process, _)| table.name(process).collect())
			.collect();
		assert!(!names.is_empty());
		assert!(
			names
				.iter()
				.all(|name| name.to_lowercase().contains("ctop")),
			"{names:?}"
		);
	}

	#[test]
	fn user_selection_shows_only_processes_of_the_user() {
		let table = sampled();
		let owners = owners_of(&table);
		let mut list = ShownProcesses::default();

		list.arrange(
			&table,
			&owners,
			Selection {
				owner: Some(Owner::User),
				..named("")
			},
		);

		let shown: Vec<_> = shown(&list, &table)
			.iter()
			.map(|(process, _)| process.key)
			.collect();
		assert!(shown.iter().any(|key| key.id == std::process::id()));
		assert!(shown.iter().all(|&key| owners.of(key) == Owner::User));
		assert!(shown.len() < table.all().len());
	}
}
