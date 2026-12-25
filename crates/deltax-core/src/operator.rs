//! The operator screen's setup: what a project shows the people who run the cell, chosen by
//! the engineer. Kept in the project folder (`operator.json`) so it travels with the project.
//!
//! The PIN that guards leaving the screen is a guard against a wrong tap, not security: it is
//! stored hashed, but anyone who can reach the computer can change the file.

use deltax_contract::files::{self, JsonFile};
use deltax_contract::*;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const FILE: &str = "operator.json";

const MAX_TITLE_CHARS: usize = 100;
const MAX_NAME_CHARS: usize = 60;
const MAX_PRODUCTS: usize = 20;
/// Vision jobs one product may name.
const MAX_ROLES: usize = 8;
const MAX_VALUES: usize = 24;
const MAX_INPUTS: usize = 12;
const PIN_DIGITS: std::ops::RangeInclusive<usize> = 4..=8;

#[derive(Serialize, Deserialize, Default, Clone)]
struct Stored {
    #[serde(default)]
    version: u32,
    #[serde(flatten)]
    setup: OperatorSetup,
    /// The number of the next product made. Never goes back: a program or a PLC that still
    /// names a deleted product must not get another one.
    #[serde(default)]
    next_product: u32,
    /// SHA-256 of the PIN, hex; `None`: no PIN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<String>,
}

#[derive(Default)]
struct Inner {
    dir: Option<PathBuf>,
    stored: Stored,
    /// Why the setup is not known (`operator.json` is damaged): what Run starts is not
    /// guessed.
    problem: Option<String>,
}

/// The operator setup of the open project.
#[derive(Default)]
pub struct OperatorStore {
    inner: Mutex<Inner>,
}

impl OperatorStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Read the setup of the project in `dir` (none yet: an empty one). One that cannot be
    /// read stays a problem ([`OperatorStore::ensure_known`]) until someone saves the setup
    /// again, also after a restart.
    pub fn open(&self, dir: &Path) {
        let path = dir.join(FILE);
        let (stored, problem) = match files::load::<Stored>(&path) {
            JsonFile::Ok(stored) => (stored, None),
            JsonFile::Corrupt(why) => (Stored::default(), Some(why)),
            // Versions up to beta.8 moved a damaged file away.
            JsonFile::Missing if files::has_kept_copy(&path) => (
                Stored::default(),
                Some("it was damaged and was not saved again since".to_string()),
            ),
            JsonFile::Missing => (Stored::default(), None),
        };
        *self.inner.lock() = Inner {
            dir: Some(dir.to_path_buf()),
            stored,
            problem,
        };
    }

    /// `Err` while nobody can tell what the setup was.
    pub fn ensure_known(&self) -> Result<()> {
        match &self.inner.lock().problem {
            None => Ok(()),
            Some(why) => Err(Error::invalid(format!(
                "What Run starts is not known: {FILE} cannot be read ({why}). An engineer checks the setup of the operator screen and saves it again."
            ))),
        }
    }

    /// The programs Run starts now, by id, as the setup says: some may be gone from the
    /// project. `None` without products (then it is the project's start list).
    pub fn chosen_programs(&self) -> Option<Vec<ProgramId>> {
        self.current_product().map(|p| p.programs)
    }

    /// A program got another id: the products that start it follow.
    pub fn program_renamed(&self, from: &str, to: &str) -> Result<bool> {
        let mut inner = self.inner.lock();
        let mut stored = inner.stored.clone();
        let mut changed = false;
        for product in &mut stored.setup.products {
            for id in product.programs.iter_mut().filter(|id| *id == from) {
                *id = to.to_string();
                changed = true;
            }
        }
        if changed {
            stored.setup.revision += 1;
            save(&inner.dir, &stored)?;
            inner.stored = stored;
        }
        Ok(changed)
    }

    /// The name of a product `uses` holds for.
    pub fn product_that(&self, uses: impl Fn(&OperatorProduct) -> bool) -> Option<String> {
        let inner = self.inner.lock();
        let products = &inner.stored.setup.products;
        products.iter().find(|p| uses(p)).map(|p| p.name.clone())
    }

    pub fn setup(&self) -> OperatorSetup {
        let inner = self.inner.lock();
        let mut setup = inner.stored.setup.clone();
        setup.has_pin = inner.stored.pin.is_some();
        setup
    }

    /// Replace the setup with `next`, checked against the project's `programs`. The PIN is
    /// kept as it is (see [`OperatorStore::set_pin`]); products without an id get one.
    pub fn set_setup(
        &self,
        next: OperatorSetup,
        programs: &[ProgramMeta],
    ) -> Result<OperatorSetup> {
        let mut inner = self.inner.lock();
        let mut stored = inner.stored.clone();
        let now = &inner.stored.setup;
        if next.revision != now.revision {
            return Err(Error::stale(
                "the operator setup",
                now.revision,
                next.revision,
            ));
        }
        stored.setup = checked(next, programs, &mut stored.next_product)?;
        if stored.setup != *now || inner.problem.is_some() {
            stored.setup.revision += 1;
        }
        save(&inner.dir, &stored)?;
        inner.stored = stored;
        inner.problem = None;
        drop(inner);
        Ok(self.setup())
    }

    /// Set the PIN (4 to 8 digits), or remove it with `None`.
    pub fn set_pin(&self, pin: Option<&str>) -> Result<OperatorSetup> {
        let hash = match pin {
            None => None,
            Some(pin) => {
                if !PIN_DIGITS.contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Error::invalid("The PIN must be 4 to 8 digits."));
                }
                Some(hash_pin(pin))
            }
        };
        // Saving now would write an empty setup over one nobody could read.
        self.ensure_known()?;
        let mut inner = self.inner.lock();
        let mut stored = inner.stored.clone();
        stored.pin = hash;
        save(&inner.dir, &stored)?;
        inner.stored = stored;
        drop(inner);
        Ok(self.setup())
    }

    /// Whether `pin` opens the screen: always, when there is no PIN.
    pub fn check_pin(&self, pin: &str) -> bool {
        match &self.inner.lock().stored.pin {
            None => true,
            Some(hash) => *hash == hash_pin(pin),
        }
    }

    /// Choose the product the operator makes next.
    pub fn select_product(&self, id: &str) -> Result<OperatorSetup> {
        let mut inner = self.inner.lock();
        if !inner.stored.setup.products.iter().any(|p| p.id == id) {
            return Err(Error::not_found(format!("product {id}")));
        }
        let mut stored = inner.stored.clone();
        stored.setup.product = Some(id.to_string());
        save(&inner.dir, &stored)?;
        inner.stored = stored;
        drop(inner);
        Ok(self.setup())
    }

    /// The product `key` means: its id, its name or its code (case ignored).
    pub fn product_for(&self, key: &str) -> Option<OperatorProduct> {
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        let inner = self.inner.lock();
        let products = &inner.stored.setup.products;
        products
            .iter()
            .find(|p| p.id == key)
            .or_else(|| products.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
            .or_else(|| {
                products
                    .iter()
                    .find(|p| !p.code.is_empty() && p.code.eq_ignore_ascii_case(key))
            })
            .cloned()
    }

    /// The Vision job (its id) the product chosen now names for `role`, with the product's
    /// name; `None` when `role` is no role of the products (then it is a job's own name).
    pub fn job_for(&self, role: &str) -> Option<(String, String)> {
        let product = self.current_product()?;
        let role = role.trim();
        product
            .jobs
            .iter()
            .find(|j| j.role.eq_ignore_ascii_case(role))
            .map(|j| (j.job.clone(), product.name.clone()))
    }

    /// The product chosen now, if the project has products.
    pub fn current_product(&self) -> Option<OperatorProduct> {
        let inner = self.inner.lock();
        let setup = &inner.stored.setup;
        let id = setup.product.as_deref()?;
        setup.products.iter().find(|p| p.id == id).cloned()
    }

    /// The input the operator may change for `var`.
    pub fn input(&self, var: &str) -> Option<OperatorInput> {
        let inner = self.inner.lock();
        inner
            .stored
            .setup
            .inputs
            .iter()
            .find(|i| i.var == var)
            .cloned()
    }
}

/// Whether `value` is one the operator may give `input`.
pub fn check_input(input: &OperatorInput, value: f64) -> Result<()> {
    let name = if input.label.is_empty() {
        &input.var
    } else {
        &input.label
    };
    if !value.is_finite() || value < input.min || value > input.max {
        return Err(Error::invalid(format!(
            "{name} must be between {} and {}.",
            input.min, input.max
        )));
    }
    if let Some(step) = input.step {
        let steps = (value - input.min) / step;
        if (steps - steps.round()).abs() > 1e-6 {
            return Err(Error::invalid(format!(
                "{name} must go in steps of {step}."
            )));
        }
    }
    Ok(())
}

fn hash_pin(pin: &str) -> String {
    let digest = Sha256::digest(format!("deltax-pro operator pin:{pin}").as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn checked(
    mut setup: OperatorSetup,
    programs: &[ProgramMeta],
    next_product: &mut u32,
) -> Result<OperatorSetup> {
    setup.title = setup.title.trim().to_string();
    if setup.title.chars().count() > MAX_TITLE_CHARS {
        return Err(Error::invalid(format!(
            "The title is longer than {MAX_TITLE_CHARS} characters."
        )));
    }
    if setup.products.len() > MAX_PRODUCTS {
        return Err(Error::invalid(format!("At most {MAX_PRODUCTS} products.")));
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut codes = BTreeSet::new();
    for product in &mut setup.products {
        product.name = product.name.trim().to_string();
        if product.name.is_empty() {
            return Err(Error::invalid("Every product needs a name."));
        }
        if product.name.chars().count() > MAX_NAME_CHARS {
            return Err(Error::invalid(format!(
                "The name “{}” is longer than {MAX_NAME_CHARS} characters.",
                product.name
            )));
        }
        if !names.insert(product.name.to_lowercase()) {
            return Err(Error::invalid(format!(
                "Two products are called “{}”.",
                product.name
            )));
        }
        if product.programs.is_empty() {
            return Err(Error::invalid(format!(
                "“{}” starts no program: choose at least one.",
                product.name
            )));
        }
        product.code = product.code.trim().to_string();
        if product.code.chars().count() > MAX_NAME_CHARS {
            return Err(Error::invalid(format!(
                "The code of “{}” is longer than {MAX_NAME_CHARS} characters.",
                product.name
            )));
        }
        if !product.code.is_empty() && !codes.insert(product.code.to_lowercase()) {
            return Err(Error::invalid(format!(
                "Two products have the code “{}”.",
                product.code
            )));
        }
        if product.jobs.len() > MAX_ROLES {
            return Err(Error::invalid(format!(
                "“{}” names more than {MAX_ROLES} Vision jobs.",
                product.name
            )));
        }
        let mut roles = BTreeSet::new();
        for job in &mut product.jobs {
            job.role = job.role.trim().to_string();
            if job.role.is_empty() {
                return Err(Error::invalid(format!(
                    "A Vision job of “{}” has no name for the programs.",
                    product.name
                )));
            }
            if job.role.chars().count() > MAX_NAME_CHARS {
                return Err(Error::invalid(format!(
                    "“{}” is longer than {MAX_NAME_CHARS} characters.",
                    job.role
                )));
            }
            if job.job.trim().is_empty() {
                return Err(Error::invalid(format!(
                    "“{}” of “{}” names no Vision job.",
                    job.role, product.name
                )));
            }
            if !roles.insert(job.role.to_lowercase()) {
                return Err(Error::invalid(format!(
                    "“{}” names two Vision jobs for “{}”.",
                    product.name, job.role
                )));
            }
        }
        let mut seen = BTreeSet::new();
        for id in &product.programs {
            if !programs.iter().any(|p| p.id == *id) {
                return Err(Error::not_found(format!("program {id}")));
            }
            if !seen.insert(id) {
                return Err(Error::invalid(format!(
                    "“{}” lists a program twice.",
                    product.name
                )));
            }
        }
        if !product.id.is_empty() && !ids.insert(product.id.clone()) {
            return Err(Error::invalid(format!(
                "Two products have the id {}.",
                product.id
            )));
        }
    }
    // A program asking for a role must get a job whatever the product: every product
    // names one for each role.
    let roles: BTreeSet<String> = setup
        .products
        .iter()
        .flat_map(|p| p.jobs.iter().map(|j| j.role.to_lowercase()))
        .collect();
    for product in &setup.products {
        for role in &roles {
            if !product.jobs.iter().any(|j| j.role.to_lowercase() == *role) {
                let shown = setup
                    .products
                    .iter()
                    .flat_map(|p| &p.jobs)
                    .find(|j| j.role.to_lowercase() == *role)
                    .map_or(role.as_str(), |j| j.role.as_str());
                return Err(Error::invalid(format!(
                    "“{}” names no Vision job for “{shown}”: every product names one for each.",
                    product.name
                )));
            }
        }
    }
    for product in &mut setup.products {
        if product.id.is_empty() {
            product.id = next_id("product", next_product, |id| ids.contains(id));
            ids.insert(product.id.clone());
        }
    }
    // The chosen product stays chosen while it exists; else the first one.
    if !setup.product.as_ref().is_some_and(|id| ids.contains(id)) {
        setup.product = setup.products.first().map(|p| p.id.clone());
    }

    if setup.values.len() > MAX_VALUES {
        return Err(Error::invalid(format!(
            "At most {MAX_VALUES} values to show."
        )));
    }
    for value in &mut setup.values {
        value.var = value.var.trim().to_string();
        value.label = value.label.trim().to_string();
        value.unit = value.unit.trim().to_string();
        if value.var.is_empty() {
            return Err(Error::invalid("Every value to show needs a variable."));
        }
    }
    if setup.inputs.len() > MAX_INPUTS {
        return Err(Error::invalid(format!(
            "At most {MAX_INPUTS} values to change."
        )));
    }
    let mut vars = BTreeSet::new();
    for input in &mut setup.inputs {
        input.var = input.var.trim().to_string();
        input.label = input.label.trim().to_string();
        input.unit = input.unit.trim().to_string();
        if input.var.is_empty() {
            return Err(Error::invalid("Every value to change needs a variable."));
        }
        if !vars.insert(input.var.clone()) {
            return Err(Error::invalid(format!(
                "{} is in the values to change twice.",
                input.var
            )));
        }
        if !input.min.is_finite() || !input.max.is_finite() || input.min >= input.max {
            return Err(Error::invalid(format!(
                "{}: the smallest value must be below the largest.",
                input.var
            )));
        }
        if let Some(step) = input.step {
            if !step.is_finite() || step <= 0.0 {
                return Err(Error::invalid(format!(
                    "{}: the step must be more than 0.",
                    input.var
                )));
            }
        }
    }
    if setup.camera.as_deref().is_some_and(|c| c.trim().is_empty()) {
        setup.camera = None;
    }
    // Derived from the stored PIN, never taken from the caller.
    setup.has_pin = false;
    Ok(setup)
}

/// Write `stored` to the project; the caller takes it over only when that worked.
fn save(dir: &Option<PathBuf>, stored: &Stored) -> Result<()> {
    let Some(dir) = dir else {
        return Ok(());
    };
    let mut stored = stored.clone();
    stored.version = 1;
    stored.setup.has_pin = false;
    files::write_json(&dir.join(FILE), &stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(id: &str) -> ProgramMeta {
        ProgramMeta {
            checked_on: Vec::new(),
            id: id.into(),
            name: id.into(),
            file: format!("{id}.gscript"),
            default_device: None,
            start_order: None,
            revision: 1,
            updated_at: 0,
        }
    }

    fn product(name: &str, programs: &[&str]) -> OperatorProduct {
        OperatorProduct {
            id: String::new(),
            name: name.into(),
            programs: programs.iter().map(|p| p.to_string()).collect(),
            ..OperatorProduct::default()
        }
    }

    #[test]
    fn products_get_ids_and_the_first_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let store = OperatorStore::new();
        store.open(dir.path());
        let programs = [program("round"), program("square")];
        let setup = store
            .set_setup(
                OperatorSetup {
                    products: vec![product("Round", &["round"]), product("Square", &["square"])],
                    ..Default::default()
                },
                &programs,
            )
            .unwrap();
        assert_eq!(setup.products[0].id, "product-1");
        assert_eq!(setup.products[1].id, "product-2");
        assert_eq!(setup.product.as_deref(), Some("product-1"));
        store.select_product("product-2").unwrap();
        assert_eq!(store.current_product().unwrap().name, "Square");

        // It is read back from the project folder.
        let again = OperatorStore::new();
        again.open(dir.path());
        assert_eq!(again.setup(), store.setup());
    }

    #[test]
    fn a_product_must_start_programs_the_project_has() {
        let store = OperatorStore::new();
        let programs = [program("round")];
        let none = OperatorSetup {
            products: vec![product("Round", &[])],
            ..Default::default()
        };
        assert_eq!(
            store.set_setup(none, &programs).unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        let gone = OperatorSetup {
            products: vec![product("Round", &["gone"])],
            ..Default::default()
        };
        assert_eq!(
            store.set_setup(gone, &programs).unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn the_pin_is_kept_hashed_and_never_taken_from_the_setup() {
        let dir = tempfile::tempdir().unwrap();
        let store = OperatorStore::new();
        store.open(dir.path());
        assert!(store.check_pin("anything"));
        assert!(store.set_pin(Some("12a4")).is_err());
        assert!(store.set_pin(Some("123")).is_err());
        assert!(store.set_pin(Some("2468")).unwrap().has_pin);
        assert!(store.check_pin("2468"));
        assert!(!store.check_pin("2469"));
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(!text.contains("2468"));

        // Saving the setup keeps the PIN, whatever `hasPin` says.
        let setup = store
            .set_setup(
                OperatorSetup {
                    title: "Line 2".into(),
                    has_pin: false,
                    ..Default::default()
                },
                &[],
            )
            .unwrap();
        assert!(setup.has_pin);
        assert!(!store.set_pin(None).unwrap().has_pin);
        assert!(store.check_pin(""));
    }

    #[test]
    fn inputs_stay_within_their_limits_and_steps() {
        let input = OperatorInput {
            var: "trays".into(),
            label: "Trays".into(),
            unit: String::new(),
            min: 1.0,
            max: 500.0,
            step: Some(1.0),
        };
        assert!(check_input(&input, 200.0).is_ok());
        assert!(check_input(&input, 0.0).is_err());
        assert!(check_input(&input, 501.0).is_err());
        assert!(check_input(&input, 2.5).is_err());
        assert!(check_input(&input, f64::NAN).is_err());
        let any = OperatorInput {
            step: None,
            ..input
        };
        assert!(check_input(&any, 2.5).is_ok());

        let store = OperatorStore::new();
        let bad = OperatorSetup {
            inputs: vec![OperatorInput {
                min: 5.0,
                max: 5.0,
                ..any.clone()
            }],
            ..Default::default()
        };
        assert!(store.set_setup(bad, &[]).is_err());
        let twice = OperatorSetup {
            inputs: vec![any.clone(), any],
            ..Default::default()
        };
        assert!(store.set_setup(twice, &[]).is_err());
    }

    #[test]
    fn an_unreadable_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"{ not json").unwrap();
        let store = OperatorStore::new();
        store.open(dir.path());
        assert_eq!(store.setup(), OperatorSetup::default());
        assert!(dir.path().join("operator.json.bad").exists());
    }
}
