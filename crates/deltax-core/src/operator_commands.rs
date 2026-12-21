//! Operator setup and execution shared by the app and line inputs.
//! Storage and validation live in `operator`. Authorization stays on the engine.
use super::*;

impl Engine {
    /// The door an operator command came through: the operator screen of the app, or the
    /// same screen in a paired browser.
    fn operator_door(origin: &CommandOrigin) -> Door {
        match origin {
            CommandOrigin::Api => Door::Remote,
            _ => Door::Operator,
        }
    }

    /// What the operator screen of the open project shows.
    pub fn operator_setup(&self) -> OperatorSetup {
        self.operator.setup()
    }

    /// The engineer chooses what the operator screen shows. The PIN is not changed here.
    pub fn set_operator_setup(
        &self,
        setup: OperatorSetup,
        origin: CommandOrigin,
    ) -> Result<OperatorSetup> {
        Self::ensure_in_app(&origin, "set up the operator screen")?;
        let jobs = self.vision.jobs();
        for product in &setup.products {
            for job in &product.jobs {
                if !job.job.trim().is_empty() && !jobs.iter().any(|j| j.id == job.job) {
                    return Err(Error::not_found(format!(
                        "the Vision job “{}” of “{}” names for “{}”",
                        job.job, product.name, job.role
                    )));
                }
            }
        }
        let before = self.operator.setup().product;
        let setup = self.operator.set_setup(setup, &self.project.programs())?;
        if setup.product != before {
            self.bus.emit(CoreEvent::Operator {});
        }
        Ok(setup)
    }

    /// Set the PIN that leaving the operator screen asks for (4 to 8 digits), or remove it.
    pub fn set_operator_pin(
        &self,
        pin: Option<String>,
        origin: CommandOrigin,
    ) -> Result<OperatorSetup> {
        Self::ensure_in_app(&origin, "change the operator PIN")?;
        self.operator.set_pin(pin.as_deref())
    }

    /// Whether `pin` lets someone leave the operator screen (always, without a PIN).
    pub fn check_operator_pin(&self, pin: &str) -> bool {
        self.operator.check_pin(pin)
    }

    /// The programs **Run** on the operator screen starts: the chosen product's, else the
    /// project's start list.
    pub(super) fn operator_programs(&self) -> Result<(Vec<ProgramMeta>, String)> {
        let Some(product) = self.operator.current_product() else {
            return Ok((self.project.start_list(), "Run".to_string()));
        };
        let programs = self.project.programs();
        let list = product
            .programs
            .iter()
            .map(|id| {
                programs
                    .iter()
                    .find(|p| p.id == *id)
                    .cloned()
                    .ok_or_else(|| {
                        Error::not_found(format!(
                            "program {id} of “{}”: it is no longer in the project",
                            product.name
                        ))
                    })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((list, format!("“{}”", product.name)))
    }

    /// The operator chooses what the cell makes next. Refused while it makes something.
    pub fn operator_select_product(
        &self,
        id: &str,
        origin: CommandOrigin,
    ) -> Result<OperatorSetup> {
        Self::ensure_in_app(&origin, "choose the product")?;
        self.select_product(id)
    }

    /// Choose the product, for every door: the operator, a PLC, a program
    /// (`selectProduct`). While the cell runs, only a product that runs the same programs:
    /// the run ends as a changeover and a run of the new product goes on with them; the
    /// programs get the new product's Vision jobs from their next picture.
    pub(crate) fn select_product(&self, id: &str) -> Result<OperatorSetup> {
        let setup = self.operator.setup();
        let next = setup
            .products
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| Error::not_found(format!("product {id}")))?;
        if setup.product.as_deref() == Some(id) {
            return Ok(setup);
        }
        let mut runs = Vec::new();
        if let Ok((list, _)) = self.operator_programs() {
            if list
                .iter()
                .any(|p| self.workers.get(&p.id).is_some_and(|w| w.state.is_active()))
            {
                let now: std::collections::BTreeSet<&str> =
                    list.iter().map(|p| p.id.as_str()).collect();
                let then: std::collections::BTreeSet<&str> =
                    next.programs.iter().map(String::as_str).collect();
                if now != then {
                    return Err(Error::new(
                        ErrorCode::Busy,
                        format!(
                            "Stop the cell before choosing “{}”: it runs other programs.",
                            next.name
                        ),
                    ));
                }
                runs = self
                    .production
                    .active()
                    .into_iter()
                    .filter(|(_, programs)| programs.iter().any(|p| now.contains(p.as_str())))
                    .map(|(run, _)| run)
                    .collect();
            }
        }
        let chosen = self.operator.select_product(id)?;
        let baseline = self.count_now();
        for run in runs {
            self.production.changeover(
                now_ms(),
                run,
                (next.id.clone(), next.name.clone()),
                baseline,
            );
        }
        self.bus.emit(CoreEvent::Operator {});
        Ok(chosen)
    }

    /// Product number `n` (from 1) in the order of the operator setup.
    pub(crate) fn product_number(&self, n: usize) -> Result<OperatorProduct> {
        let setup = self.operator.setup();
        n.checked_sub(1)
            .and_then(|i| setup.products.get(i))
            .cloned()
            .ok_or_else(|| {
                Error::not_found(format!(
                    "product {n}: the project has {}",
                    setup.products.len()
                ))
            })
    }

    /// **Run** on the operator screen: start the chosen product's programs (or the start
    /// list), like Run project.
    pub async fn operator_run(&self, origin: CommandOrigin) -> Result<Vec<WorkerInfo>> {
        Self::ensure_in_app(&origin, "run the cell from the operator screen")?;
        self.run_cell(Self::operator_door(&origin), origin).await
    }

    /// Run the cell, for every door: the operator screen, a PLC, a Start button.
    pub(super) async fn run_cell(
        &self,
        door: Door,
        origin: CommandOrigin,
    ) -> Result<Vec<WorkerInfo>> {
        let (list, what) = self.operator_programs()?;
        if list.is_empty() {
            return Err(Error::invalid(
                "Nothing is set to run yet: the engineer chooses the programs first.",
            ));
        }
        let product = self.operator.current_product().map(|p| (p.id, p.name));
        let baseline = self.count_now();
        let started = self.run_list(&list, &what, origin).await?;
        self.begin_production_run(product, &list, door, baseline);
        Ok(started)
    }

    /// **Stop** on the operator screen: stop the programs Run started, and only those. A
    /// robot stopped while it moves must be homed again before the next Run; the global
    /// STOP is what halts every device and program.
    pub async fn operator_stop(&self, origin: CommandOrigin) -> Result<()> {
        Self::ensure_in_app(&origin, "stop the cell from the operator screen")?;
        let (list, _) = self.operator_programs()?;
        let ids: Vec<ProgramId> = list.iter().map(|p| p.id.clone()).collect();
        self.production
            .note_stop(Some(&ids), Self::operator_door(&origin), false);
        for program in &list {
            if self
                .workers
                .get(&program.id)
                .is_some_and(|w| w.state.is_active())
            {
                self.workers.stop(&program.id).await?;
            }
        }
        Ok(())
    }

    /// The operator changes one of the values the engineer let them change, within its
    /// limits. The variable keeps whether it is saved with the project (new ones are).
    pub fn operator_set_value(&self, var: &str, value: f64, origin: CommandOrigin) -> Result<()> {
        Self::ensure_in_app(&origin, "change operator values")?;
        let input = self.operator.input(var).ok_or_else(|| {
            Error::new(
                ErrorCode::PermissionDenied,
                format!("{var} is not one of the values the operator may change."),
            )
        })?;
        operator::check_input(&input, value)?;
        let persistent = self.get_var(var).map(|v| v.persistent).unwrap_or(true);
        self.project.set(var, VarValue::Number(value), persistent)
    }
}
