//! How a codebase divides into modules, by its folders alone: its packages, or
//! the folders of one that is large or has none.
//!
//! The parts of a prompt are chosen by module, so that a codebase of fifty
//! packages does not reach the agent as the few that everything else uses.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use cairn_core::NodeCategory;
use cairn_core::atlas::Atlas;

/// The files that make their folder a package. More kinds than the package level
/// of the map has: here a wrong one costs a line of a prompt.
const MANIFESTS: [&str; 10] = [
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
    "mix.exs",
];

/// Folders beside the product. One is a single module, whatever is in it, and
/// not one that has to be told. The folders that `cairn-paths` holds to be beside
/// the program (`is_beside_the_program`) are all here.
const ASIDE: [&str; 24] = [
    "__fixtures__",
    "bench",
    "benches",
    "benchmarks",
    "demo",
    "demos",
    "doc",
    "docs",
    "e2e",
    "example",
    "examples",
    "fixture",
    "fixtures",
    "sample",
    "samples",
    "scripts",
    "test",
    "test-data",
    "test_data",
    "testdata",
    "tests",
    "third_party",
    "vendor",
    "__tests__",
];

/// The fewest files of a module that has to be told, and of a folder that is
/// one when what is around it was opened for its size.
const LEAST_FILES: usize = 3;

/// A folder with more files than this, and than this share (as 1 / N) of the
/// codebase, is opened.
const MOST_FILES: usize = 40;
const MOST_SHARE: usize = 8;

/// A module: a folder, and its files that are in no module below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Module {
    /// The folder with a `/` at its end, or nothing for the top of the
    /// codebase.
    pub path: String,
    /// Its files, as positions in the list that was divided.
    pub files: Vec<usize>,
    /// Whether it is examples, tests, documents or the like: beside the product.
    pub aside: bool,
}

impl Module {
    /// Whether it belongs to the product and is more than a file or two.
    pub fn is_main(&self) -> bool {
        self.files.len() >= LEAST_FILES && !self.aside
    }
}

/// Whether the product is made of files or nodes of this category, and not
/// described, tested, built or deployed by them.
pub(crate) fn is_product(category: NodeCategory) -> bool {
    matches!(category, NodeCategory::Code | NodeCategory::Data)
}

/// The modules of `atlas`, with its files by their positions.
pub(crate) fn of(atlas: &Atlas) -> Vec<Module> {
    let files = atlas.files.iter();
    modules(files.map(|f| (f.path.as_str(), is_product(f.category))))
}

/// How many of its group come before each of a list, by the `groups` they are in,
/// so that sorted by it the groups take turns. One in no group comes last.
pub(crate) fn turns(groups: impl IntoIterator<Item = Option<usize>>) -> Vec<usize> {
    let mut seen: HashMap<usize, usize> = HashMap::new();
    let mut turn = |group: Option<usize>| {
        let Some(group) = group else {
            return usize::MAX;
        };
        let n = seen.entry(group).or_insert(0);
        *n += 1;
        *n - 1
    };
    groups.into_iter().map(&mut turn).collect()
}

/// `items` with the first of each group before the second of any.
pub(crate) fn take_turns<T>(items: Vec<T>, group: impl Fn(&T) -> usize) -> Vec<T> {
    let turns = turns(items.iter().map(|i| Some(group(i))));
    let mut items: Vec<(usize, T)> = turns.into_iter().zip(items).collect();
    items.sort_by_key(|(turn, _)| *turn);
    items.into_iter().map(|(_, item)| item).collect()
}

/// For each of `files` files, the position of its module in `modules`.
pub(crate) fn of_files(modules: &[Module], files: usize) -> Vec<Option<usize>> {
    let mut of = vec![None; files];
    for (m, module) in modules.iter().enumerate() {
        for &f in &module.files {
            of[f] = Some(m);
        }
    }
    of
}

/// Divides `files`, sorted by path, into modules, sorted by path. With each path
/// goes whether it is code of the product; the others only say where the
/// packages are.
fn modules<'a>(files: impl IntoIterator<Item = (&'a str, bool)>) -> Vec<Module> {
    let mut packages = BTreeSet::new();
    let mut top = false;
    let mut product = Vec::new();
    for (i, (path, is_product)) in files.into_iter().enumerate() {
        let (dir, name) = split(path);
        top |= dir.is_empty();
        if MANIFESTS.contains(&name) {
            packages.insert(dir);
        }
        if is_product {
            product.push((i, path));
        }
    }
    let mut cut = Cut {
        packages,
        is_system: !top,
        most: MOST_FILES.max(product.len() / MOST_SHARE),
        out: Vec::new(),
    };
    cut.folder("", &product);
    cut.out.sort_by(|a, b| a.path.cmp(&b.path));
    cut.out
}

/// The folder of `path`, with its `/`, and the name in it.
fn split(path: &str) -> (&str, &str) {
    path.split_at(path.rfind('/').map_or(0, |i| i + 1))
}

struct Cut<'a> {
    /// The folders with a manifest.
    packages: BTreeSet<&'a str>,
    /// Whether no file at all is at the top, as in a system: its folders are
    /// repositories, each with a name of its own.
    is_system: bool,
    /// The most files of a folder that stays whole.
    most: usize,
    out: Vec<Module>,
}

impl<'a> Cut<'a> {
    /// Whether a folder below `dir` is a package.
    fn holds_packages(&self, dir: &str) -> bool {
        let below = self.packages.range(dir..);
        let mut below = below.take_while(|p| p.starts_with(dir));
        below.any(|p| *p != dir)
    }

    /// Whether the last folder of `dir` is one beside the product. No folder
    /// below such a one is looked at. Below `src/main/` the folders are the name of
    /// a package, which can be `com.example`.
    fn is_aside(&self, dir: &str) -> bool {
        let path = dir.trim_end_matches('/');
        let name = path.rsplit('/').next().unwrap_or(path);
        let is_repository = self.is_system && name == path && self.packages.contains(dir);
        let is_named = dir.contains("src/main/");
        ASIDE.contains(&name) && !is_repository && !is_named
    }

    fn folder(&mut self, dir: &'a str, files: &[(usize, &'a str)]) {
        let mut own = Vec::new();
        let mut folders: BTreeMap<&'a str, Vec<(usize, &'a str)>> = BTreeMap::new();
        for &(i, path) in files {
            match path[dir.len()..].find('/') {
                Some(end) => {
                    let below = &path[..=dir.len() + end];
                    folders.entry(below).or_default().push((i, path));
                }
                None => own.push(i),
            }
        }
        let only_folders = own.is_empty() && !self.packages.contains(dir);
        let is_wide = only_folders || files.len() > self.most || self.holds_packages(dir);
        let opened = dir.is_empty() || (is_wide && !self.is_aside(dir));
        if !opened {
            return self.module(dir, files.iter().map(|f| f.0).collect());
        }
        for (below, files) in folders {
            let is_small = files.len() < LEAST_FILES;
            if is_small && !self.packages.contains(below) && !self.holds_packages(below) {
                own.extend(files.iter().map(|f| f.0));
            } else {
                self.folder(below, &files);
            }
        }
        if !own.is_empty() {
            own.sort_unstable();
            self.module(dir, own);
        }
    }

    fn module(&mut self, dir: &str, files: Vec<usize>) {
        self.out.push(Module {
            path: dir.to_owned(),
            aside: self.is_aside(dir),
            files,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_take_turns() {
        let groups = [Some(4), Some(4), None, Some(1), Some(4), Some(1)];
        assert_eq!(turns(groups), [0, 1, usize::MAX, 0, 2, 1]);
    }

    /// `n` files of code in `dir`.
    fn code(dir: &str, n: usize) -> Vec<(String, bool)> {
        (0..n).map(|i| (format!("{dir}/f{i}.ts"), true)).collect()
    }

    fn found(files: &[Vec<(String, bool)>]) -> Vec<(String, usize, bool)> {
        let mut files: Vec<(String, bool)> = files.concat();
        files.sort();
        let modules = modules(files.iter().map(|(p, code)| (p.as_str(), *code)));
        let mut all: Vec<usize> = modules.iter().flat_map(|m| m.files.clone()).collect();
        all.sort_unstable();
        let expected: Vec<usize> = (0..files.len()).filter(|&i| files[i].1).collect();
        assert_eq!(all, expected, "every file of the product is in one module");
        modules
            .into_iter()
            .map(|m| {
                let is_main = m.is_main();
                (m.path, m.files.len(), is_main)
            })
            .collect()
    }

    fn m(path: &str, files: usize, main: bool) -> (String, usize, bool) {
        (path.to_owned(), files, main)
    }

    #[test]
    fn a_package_is_a_module_however_deep_its_folders_go() {
        let manifest = |dir: &str| vec![(format!("{dir}/package.json"), false)];
        let modules = found(&[
            vec![("package.json".to_owned(), false)],
            manifest("core/kernel"),
            code("core/kernel/src/worker", 6),
            code("core/kernel/src/client", 4),
            manifest("modules/mail"),
            code("modules/mail/src", 3),
            manifest("modules/tiny"),
            code("modules/tiny/src", 1),
            manifest("examples/one"),
            code("examples/one/src", 5),
            manifest("examples/two"),
            code("examples/two/src", 1),
        ]);
        assert_eq!(
            modules,
            [
                m("core/kernel/", 10, true),
                m("examples/", 6, false),
                m("modules/mail/", 3, true),
                m("modules/tiny/", 1, false),
            ]
        );
    }

    #[test]
    fn the_package_com_example_is_no_example() {
        let modules = found(&[
            vec![("pom.xml".to_owned(), false)],
            code("src/main/java/com/example/shop/cart", 30),
            code("src/main/java/com/example/shop/pay", 25),
            code("src/test/java/com/example/shop", 9),
        ]);
        assert_eq!(
            modules,
            [
                m("src/main/java/com/example/shop/cart/", 30, true),
                m("src/main/java/com/example/shop/pay/", 25, true),
                m("src/test/", 9, false),
            ]
        );
    }

    #[test]
    fn a_repository_of_a_system_is_not_beside_the_product_for_its_name() {
        let member = |dir: &str| vec![(format!("{dir}/package.json"), false)];
        let system = [
            member("api"),
            code("api/src", 3),
            member("demo"),
            code("demo/src", 5),
            code("demo/examples", 3),
        ];
        assert_eq!(found(&system), [m("api/", 3, true), m("demo/", 8, true),]);
        // With a file at the top it is one repository.
        let one = [&system[..], &[vec![("README.md".to_owned(), false)]]].concat();
        assert_eq!(found(&one)[1], m("demo/", 8, false));
    }

    #[test]
    fn a_folder_that_only_holds_folders_is_opened() {
        let modules = found(&[code("services/pay", 4), code("services/ship/api", 5)]);
        assert_eq!(
            modules,
            [
                m("services/pay/", 4, true),
                m("services/ship/api/", 5, true)
            ]
        );
    }

    #[test]
    fn one_large_package_is_opened_and_its_small_folders_stay_with_it() {
        let modules = found(&[
            vec![("Cargo.toml".to_owned(), false)],
            code("src", 5),
            code("src/store", 30),
            code("src/router", 20),
            code("src/util", 2),
        ]);
        assert_eq!(
            modules,
            [
                m("src/", 7, true),
                m("src/router/", 20, true),
                m("src/store/", 30, true),
            ]
        );
        // The same folders with little in them are one module.
        let modules = found(&[code("src", 5), code("src/store", 6), code("src/router", 4)]);
        assert_eq!(modules, [m("src/", 15, true)]);
    }

    #[test]
    fn nothing_and_files_at_the_top_are_no_trouble() {
        assert_eq!(found(&[]), []);
        let top = vec![("a.py".to_owned(), true), ("b.py".to_owned(), true)];
        assert_eq!(
            found(&[top, code("docs", 3)]),
            [m("", 2, false), m("docs/", 3, false)]
        );
    }
}
