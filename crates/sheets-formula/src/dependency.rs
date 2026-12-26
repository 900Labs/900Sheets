use crate::ast::{BinOp, Expr, MAX_EXPANDED_REFERENCES};
use crate::parser::Parser;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellKey {
    pub sheet_id: u64,
    pub row: u32,
    pub col: u32,
}

impl CellKey {
    pub const fn new(sheet_id: u64, row: u32, col: u32) -> Self {
        Self { sheet_id, row, col }
    }
}

#[derive(Clone, Default)]
pub struct DependencyGraph {
    deps: HashMap<CellKey, HashSet<CellKey>>,
    dependents: HashMap<CellKey, HashSet<CellKey>>,
    volatile_formulas: HashSet<CellKey>,
    non_flat_formulas: HashSet<CellKey>,
}

impl DependencyGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.deps.clear();
        self.dependents.clear();
        self.volatile_formulas.clear();
        self.non_flat_formulas.clear();
    }

    pub fn set_formula(&mut self, row: u32, col: u32, formula: &str) -> Result<(), String> {
        self.set_formula_on_sheet(0, row, col, formula, |_| None)
    }

    pub fn set_formula_on_sheet<F>(
        &mut self,
        sheet_id: u64,
        row: u32,
        col: u32,
        formula: &str,
        resolve_sheet: F,
    ) -> Result<(), String>
    where
        F: Fn(&str) -> Option<u64>,
    {
        let expr = Parser::parse_formula(formula).map_err(|error| error.to_string())?;
        let mut refs = HashSet::new();
        expr.for_each_qualified_reference(MAX_EXPANDED_REFERENCES, &mut |reference| {
            if let Some(target_sheet) = reference
                .sheet
                .as_deref()
                .and_then(&resolve_sheet)
                .or_else(|| reference.sheet.is_none().then_some(sheet_id))
            {
                refs.insert(CellKey::new(target_sheet, reference.row, reference.col));
            }
        })
        .map_err(|error| error.to_string())?;
        let cell = CellKey::new(sheet_id, row, col);

        let old_deps = self.remove_formula_edges(cell);
        self.insert_formula_edges(cell, refs);

        if self.has_circular_ref_key(cell) {
            self.remove_formula_edges(cell);
            if let Some(old_deps) = old_deps {
                self.insert_formula_edges(cell, old_deps);
            }
            return Err(format!(
                "Circular reference detected at sheet {sheet_id}, ({row}, {col})"
            ));
        }

        if contains_volatile_function(&expr) {
            self.volatile_formulas.insert(cell);
        } else {
            self.volatile_formulas.remove(&cell);
        }
        if is_flat_scalar_formula(&expr) {
            self.non_flat_formulas.remove(&cell);
        } else {
            self.non_flat_formulas.insert(cell);
        }
        Ok(())
    }

    fn remove_formula_edges(&mut self, cell: CellKey) -> Option<HashSet<CellKey>> {
        let old_deps = self.deps.remove(&cell)?;
        for dep in &old_deps {
            if let Some(dependents) = self.dependents.get_mut(dep) {
                dependents.remove(&cell);
                if dependents.is_empty() {
                    self.dependents.remove(dep);
                }
            }
        }
        Some(old_deps)
    }

    fn insert_formula_edges(&mut self, cell: CellKey, refs: HashSet<CellKey>) {
        for dep in &refs {
            self.dependents.entry(*dep).or_default().insert(cell);
        }
        self.deps.insert(cell, refs);
    }

    pub fn clear_cell(&mut self, row: u32, col: u32) {
        self.clear_cell_key(CellKey::new(0, row, col));
    }

    pub fn clear_cell_key(&mut self, cell: CellKey) {
        self.remove_formula_edges(cell);
        self.volatile_formulas.remove(&cell);
        self.non_flat_formulas.remove(&cell);
    }

    pub fn formula_cells(&self) -> impl ExactSizeIterator<Item = CellKey> + '_ {
        self.deps.keys().copied()
    }

    pub fn has_volatile_formulas(&self) -> bool {
        !self.volatile_formulas.is_empty()
    }

    /// Look up the input chain once across all roots. Unrelated volatile
    /// formulas on the same sheet need not prevent a deterministic sort.
    pub fn depends_on_volatile(&self, roots: impl IntoIterator<Item = CellKey>) -> bool {
        if !self.has_volatile_formulas() {
            return false;
        }
        let mut seen = HashSet::new();
        let mut pending = Vec::new();
        for root in roots {
            pending.push(root);
            while let Some(cell) = pending.pop() {
                if !seen.insert(cell) {
                    continue;
                }
                if self.volatile_formulas.contains(&cell) {
                    return true;
                }
                if let Some(inputs) = self.deps.get(&cell) {
                    pending.extend(
                        inputs
                            .iter()
                            .filter(|input| self.deps.contains_key(input))
                            .copied(),
                    );
                }
            }
        }
        false
    }

    /// Returns unique referenced coordinates when every formula uses at most
    /// two scalar literals or local cell references. The caller must check
    /// the actual cell types at those references, including formula chains.
    pub fn flat_scalar_inputs(&self) -> Option<impl Iterator<Item = CellKey> + '_> {
        self.non_flat_formulas
            .is_empty()
            .then(|| self.dependents.keys().copied())
    }

    pub fn get_dependencies(&self, row: u32, col: u32) -> Option<&HashSet<CellKey>> {
        self.get_dependencies_key(CellKey::new(0, row, col))
    }

    pub fn get_dependencies_key(&self, cell: CellKey) -> Option<&HashSet<CellKey>> {
        self.deps.get(&cell)
    }

    pub fn get_dependents(&self, row: u32, col: u32) -> Option<&HashSet<CellKey>> {
        self.get_dependents_key(CellKey::new(0, row, col))
    }

    pub fn get_dependents_key(&self, cell: CellKey) -> Option<&HashSet<CellKey>> {
        self.dependents.get(&cell)
    }

    pub fn get_all_dependents(&self, row: u32, col: u32) -> HashSet<CellKey> {
        self.get_all_dependents_key(CellKey::new(0, row, col))
    }

    pub fn get_all_dependents_key(&self, cell: CellKey) -> HashSet<CellKey> {
        let mut result = HashSet::new();
        let mut queue = vec![cell];
        let mut visited = HashSet::from([cell]);

        while let Some(cell) = queue.pop() {
            if let Some(dependents) = self.dependents.get(&cell) {
                for dependent in dependents {
                    if visited.insert(*dependent) {
                        result.insert(*dependent);
                        queue.push(*dependent);
                    }
                }
            }
        }
        result
    }

    pub fn has_circular_ref(&self, row: u32, col: u32) -> bool {
        self.has_circular_ref_key(CellKey::new(0, row, col))
    }

    pub fn has_circular_ref_key(&self, cell: CellKey) -> bool {
        // Keep the DFS on the heap and visit each completed subgraph only once.
        // Formula chains can be deep, and shared dependencies otherwise turn a
        // cycle check into exponential work even when there is no cycle.
        let mut visiting = HashSet::new();
        let mut complete = HashSet::new();
        let mut pending = vec![(cell, false)];
        while let Some((cell, exiting)) = pending.pop() {
            if exiting {
                visiting.remove(&cell);
                complete.insert(cell);
                continue;
            }
            if complete.contains(&cell) {
                continue;
            }
            if !visiting.insert(cell) {
                return true;
            }
            pending.push((cell, true));
            if let Some(deps) = self.deps.get(&cell) {
                for dep in deps {
                    pending.push((*dep, false));
                }
            }
        }
        false
    }

    pub fn topological_sort(&self) -> Vec<CellKey> {
        let mut in_degree: HashMap<CellKey, usize> = HashMap::new();
        for (cell, deps) in &self.deps {
            in_degree.entry(*cell).or_insert(0);
            for dep in deps {
                in_degree.entry(*dep).or_insert(0);
                *in_degree.entry(*cell).or_insert(0) += 1;
            }
        }

        let mut ready: Vec<_> = in_degree
            .iter()
            .filter_map(|(cell, degree)| (*degree == 0).then_some(*cell))
            .collect();
        ready.sort();
        let mut queue: VecDeque<_> = ready.into();
        let mut result = Vec::new();
        while let Some(cell) = queue.pop_front() {
            result.push(cell);
            if let Some(dependents) = self.dependents.get(&cell) {
                let mut dependents: Vec<_> = dependents.iter().copied().collect();
                dependents.sort();
                for dependent in dependents {
                    if let Some(degree) = in_degree.get_mut(&dependent) {
                        *degree -= 1;
                        if *degree == 0 {
                            queue.push_back(dependent);
                        }
                    }
                }
            }
        }
        result
    }
}

fn is_flat_scalar_formula(expr: &Expr) -> bool {
    let is_operand = |expr: &Expr| {
        matches!(
            expr,
            Expr::Number(_) | Expr::Boolean(_) | Expr::CellRef { sheet: None, .. }
        )
    };
    match expr {
        Expr::BinOp {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Pow | BinOp::Mod,
            left,
            right,
        } => is_operand(left) && is_operand(right),
        _ => is_operand(expr),
    }
}

fn contains_volatile_function(expr: &Expr) -> bool {
    match expr {
        Expr::Function { name, args } => {
            matches!(name.as_str(), "RAND" | "RANDBETWEEN" | "NOW" | "TODAY")
                || args.iter().any(contains_volatile_function)
        }
        Expr::BinOp { left, right, .. } => {
            contains_volatile_function(left) || contains_volatile_function(right)
        }
        Expr::UnaryOp { operand, .. } => contains_volatile_function(operand),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volatile_formula_index_follows_successful_graph_changes() {
        let mut graph = DependencyGraph::new();
        graph.set_formula(0, 0, "IF(B1,rand(),0)").unwrap();
        assert!(graph.has_volatile_formulas());
        assert_eq!(graph.formula_cells().len(), 1);
        assert!(graph.set_formula(0, 0, "A1+1").is_err());
        assert!(graph.has_volatile_formulas());
        graph.set_formula(0, 0, "B1+1").unwrap();
        assert!(!graph.has_volatile_formulas());
        graph.set_formula(1, 0, "TODAY()").unwrap();
        graph.clear_cell(1, 0);
        assert!(!graph.has_volatile_formulas());
        assert_eq!(graph.formula_cells().len(), 1);
        graph.set_formula(1, 0, "NOW()").unwrap();
        graph.clear();
        assert!(!graph.has_volatile_formulas());
        assert_eq!(graph.formula_cells().len(), 0);
    }

    #[test]
    fn stable_sheet_ids_are_part_of_dependency_keys() {
        let mut graph = DependencyGraph::new();
        graph
            .set_formula_on_sheet(20, 0, 0, "Data!B1+C1", |name| {
                (name == "Data").then_some(10)
            })
            .unwrap();
        let deps = graph.get_dependencies_key(CellKey::new(20, 0, 0)).unwrap();
        assert!(deps.contains(&CellKey::new(10, 0, 1)));
        assert!(deps.contains(&CellKey::new(20, 0, 2)));
    }

    #[test]
    fn cross_sheet_cycle_is_rejected_and_rolled_back() {
        let mut graph = DependencyGraph::new();
        let resolve = |name: &str| match name {
            "First" => Some(1),
            "Second" => Some(2),
            _ => None,
        };
        graph
            .set_formula_on_sheet(1, 0, 0, "Second!A1", resolve)
            .unwrap();
        assert!(graph
            .set_formula_on_sheet(2, 0, 0, "First!A1", resolve)
            .is_err());
        assert!(graph.get_dependencies_key(CellKey::new(2, 0, 0)).is_none());
    }

    #[test]
    fn workbook_wide_dependents_and_order_cross_sheet_boundaries() {
        let mut graph = DependencyGraph::new();
        graph
            .set_formula_on_sheet(2, 0, 0, "First!A1", |name| (name == "First").then_some(1))
            .unwrap();
        graph
            .set_formula_on_sheet(3, 0, 0, "Second!A1", |name| (name == "Second").then_some(2))
            .unwrap();
        let all = graph.get_all_dependents_key(CellKey::new(1, 0, 0));
        assert_eq!(
            all,
            HashSet::from([CellKey::new(2, 0, 0), CellKey::new(3, 0, 0)])
        );
        let sorted = graph.topological_sort();
        let positions = |key| {
            sorted
                .iter()
                .position(|candidate| *candidate == key)
                .unwrap()
        };
        assert!(positions(CellKey::new(1, 0, 0)) < positions(CellKey::new(2, 0, 0)));
        assert!(positions(CellKey::new(2, 0, 0)) < positions(CellKey::new(3, 0, 0)));
    }

    #[test]
    fn formula_replacement_rolls_back_on_cycle() {
        let mut graph = DependencyGraph::new();
        graph.set_formula(0, 0, "C1").unwrap();
        graph.set_formula(0, 1, "A1").unwrap();
        assert!(graph.set_formula(0, 0, "B1").is_err());
        let deps = graph.get_dependencies(0, 0).unwrap();
        assert!(deps.contains(&CellKey::new(0, 0, 2)));
    }

    #[test]
    fn huge_range_dependency_is_rejected_without_materialization() {
        let mut graph = DependencyGraph::new();
        let error = graph.set_formula(0, 0, "SUM(A1:XFD1000000)").unwrap_err();
        assert!(error.contains("safe reference limit"));
        assert!(graph.get_dependencies(0, 0).is_none());
    }

    #[test]
    fn cycle_check_handles_deep_chains_without_recursive_stack_growth() {
        let mut graph = DependencyGraph::new();
        for row in 0..50_000 {
            graph.insert_formula_edges(
                CellKey::new(0, row, 0),
                HashSet::from([CellKey::new(0, row + 1, 0)]),
            );
        }
        assert!(!graph.has_circular_ref(0, 0));
        graph.insert_formula_edges(
            CellKey::new(0, 50_000, 0),
            HashSet::from([CellKey::new(0, 0, 0)]),
        );
        assert!(graph.has_circular_ref(0, 0));
    }

    #[test]
    fn cycle_check_visits_shared_dependency_subgraphs_once() {
        let mut graph = DependencyGraph::new();
        // Only 82 cells, but rewalking every path would require 2^40 visits.
        for row in 0..40 {
            for col in 0..2 {
                graph.insert_formula_edges(
                    CellKey::new(0, row, col),
                    HashSet::from([CellKey::new(0, row + 1, 0), CellKey::new(0, row + 1, 1)]),
                );
            }
        }
        assert!(!graph.has_circular_ref(0, 0));
        assert!(graph.set_formula(40, 0, "A1").is_err());
        assert!(graph.get_dependencies(40, 0).is_none());
        assert!(!graph.has_circular_ref(0, 0));
    }
}
