//! The command line's arguments: what is not an option is positional, an
//! option takes the next argument unless it is a flag.

const FLAGS: [&str; 1] = ["--json"];

pub struct Arguments {
    positional: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

impl Arguments {
    pub fn parse(
        mut arguments: impl Iterator<Item = String>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut positional = Vec::new();
        let mut options = Vec::new();
        while let Some(argument) = arguments.next() {
            if !argument.starts_with("--") {
                positional.push(argument);
                continue;
            }
            if FLAGS.contains(&argument.as_str()) {
                options.push((argument, None));
                continue;
            }
            let value = arguments
                .next()
                .ok_or_else(|| format!("{argument} wants a value"))?;
            if value.starts_with("--") {
                return Err(format!("{argument} wants a value, not {value}").into());
            }
            options.push((argument, Some(value)));
        }
        Ok(Self {
            positional,
            options,
        })
    }

    /// The first positional argument.
    pub fn first(&self) -> Option<&str> {
        self.positional.first().map(String::as_str)
    }

    /// The positional argument at `index`, if there is one.
    pub fn get(&self, index: usize) -> Option<&str> {
        self.positional.get(index).map(String::as_str)
    }

    /// The value of an option, if it was given.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(option, _)| option == name)
            .and_then(|(_, value)| value.as_deref())
    }

    /// Every value of an option that may be given more than once.
    pub fn values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.options
            .iter()
            .filter(move |(option, _)| option == name)
            .filter_map(|(_, value)| value.as_deref())
    }

    /// Whether a flag was given.
    pub fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(option, _)| option == name)
    }

    /// The stretch of sampled times a command runs the graph over: `--from`,
    /// `--to` and `--step` cut the graph's own times down to a stretch and a
    /// stride through it, and `--at T` ends the run at T — the times before it
    /// are what warm-starts the solve at T, so the answer there is the one the
    /// whole clip gives, without solving the times after it. Without any of
    /// them every time the graph asks for is run.
    pub fn window(&self) -> Result<agent_animation_graph::Window, Box<dyn std::error::Error>> {
        let number = |name: &str| -> Result<Option<f64>, Box<dyn std::error::Error>> {
            self.value(name)
                .map(str::parse)
                .transpose()
                .map_err(Into::into)
        };
        let to = match (number("--at")?, number("--to")?) {
            (Some(at), _) => Some(at),
            (None, to) => to,
        };
        Ok(agent_animation_graph::Window {
            from: number("--from")?,
            to,
            step: number("--step")?,
        })
    }
}
