//! The operator's description of each step, per language, from `config/step_descriptions.yaml`
//! (the error catalogs' format: one field per language under each key).

use std::collections::HashMap;

use saphyr::{LoadableYamlNode, Yaml};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Nl,
}

impl Language {
    fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Nl => "nl",
        }
    }
}

pub struct Descriptions {
    /// Step name (with its scopes) → language code → text.
    steps: HashMap<String, HashMap<String, String>>,
}

impl Descriptions {
    pub fn recipe() -> Self {
        Self::parse(include_str!("../config/step_descriptions.yaml")).expect("config/step_descriptions.yaml")
    }

    /// Every step must have a text for every language the file lists.
    pub fn parse(yaml: &str) -> Result<Self, String> {
        let docs = Yaml::load_from_str(yaml).map_err(|e| e.to_string())?;
        let doc = docs.first().ok_or("empty file")?;
        let languages: Vec<&str> = doc.as_mapping_get("languages")
            .and_then(Yaml::as_sequence)
            .ok_or("no languages list")?
            .iter()
            .map(|l| l.as_str().ok_or("a language is not a string"))
            .collect::<Result<_, _>>()?;
        let mut steps = HashMap::new();
        for (step, texts) in doc.as_mapping_get("steps").and_then(Yaml::as_mapping).ok_or("no steps mapping")? {
            let step = step.as_str().ok_or("a step name is not a string")?;
            let mut by_language = HashMap::new();
            for &language in &languages {
                let text = texts.as_mapping_get(language).and_then(Yaml::as_str).ok_or(format!("step {step} has no {language} text"))?;
                by_language.insert(language.to_owned(), text.to_owned());
            }
            steps.insert(step.to_owned(), by_language);
        }
        Ok(Self { steps })
    }

    pub fn get(&self, step: &str, language: Language) -> Option<&str> {
        self.steps.get(step)?.get(language.code()).map(String::as_str)
    }

    #[cfg(test)]
    pub fn steps(&self) -> impl Iterator<Item = &str> {
        self.steps.keys().map(String::as_str)
    }
}
