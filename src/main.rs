use anyhow::{Context, Result};
use reqwest::get;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, env, fmt};

const API_URL: &str = "https://models.dev/api.json";

#[derive(Deserialize, Debug)]
struct Provider {
    id: String,
    npm: String,
    name: String,
    models: HashMap<String, Model>,
    api: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
struct Model {
    id: String,
    name: String,
    reasoning: bool,
    tool_call: bool,
    limit: ModelLimit,
    reasoning_options: Option<Vec<ReasoningOptions>>,
    status: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct VCModel {
    id: String,
    name: String,
    url: String,
    #[serde(rename = "toolCalling")]
    tool_calling: bool,
    vision: bool,
    thinking: bool,
    #[serde(rename = "supportsReasoningEffort")]
    #[serde(skip_serializing_if = "Option::is_none")]
    supports_reasoning_effort: Option<Vec<String>>,
    #[serde(rename = "maxInputTokens")]
    max_input_tokens: u32,
    #[serde(rename = "maxOutputTokens")]
    max_output_tokens: u32,
}

impl Model {
    fn to_vsc_model(&self, url: &str) -> VCModel {
        let sse = match &self.reasoning_options {
            Some(options) => options
                .iter()
                .filter_map(|opt| opt.values.clone())
                .flatten()
                .collect(),
            None => None,
        };
        VCModel {
            id: self.id.clone(),
            name: self.name.clone(),
            url: url.to_string(),
            tool_calling: self.tool_call,
            vision: true,
            thinking: self.reasoning,
            supports_reasoning_effort: sse,
            max_input_tokens: self.limit.context,
            max_output_tokens: self.limit.output,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct ReasoningOptions {
    #[serde(rename = "type")]
    tipo: String,
    values: Option<Vec<Option<String>>>,
}

#[derive(Deserialize, Debug, Clone)]
struct ModelLimit {
    context: u32,
    output: u32,
}

enum Resultado {
    String(String),
    Provider(Provider),
    Model(Model),
}

type Providers = HashMap<String, Provider>;

fn update_vsc_vendors(models_dev: &Providers, actual: &mut VCVendors) -> Result<()> {
    for vendor in actual.iter_mut() {
        if vendor.vendor != "customendpoint" {
            continue;
        }
        if let Some(id) = &vendor.id {
            if let Some(provider) = models_dev.get(id) {
                let api = provider.api.as_ref();
                vendor.models = Some(
                    provider
                        .models
                        .values()
                        .filter(|m| {
                            if let Some(status) = &m.status
                                && status == "deprecated"
                            {
                                false
                            } else {
                                m.limit.context >= 100_100
                            }
                        })
                        .map(|model| model.to_vsc_model(api.unwrap()))
                        .collect(),
                );
            } else {
                return Err(anyhow::anyhow!(
                    "Proveedor no encontrado en models.dev: {}",
                    id
                ));
            }
        } else {
            continue;
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct VCVendor {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    vendor: String,
    #[serde(rename = "apiKey")]
    api_key: String,
    #[serde(rename = "apiType")]
    #[serde(skip_serializing_if = "Option::is_none")]
    api_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<Vec<VCModel>>,
}

type VCVendors = Vec<VCVendor>;

async fn get_providers() -> Result<Providers> {
    let providers: Providers = get(API_URL)
        .await?
        .json::<Providers>()
        .await
        .context("Fallo al obtener proveedores")?;
    Ok(providers)
}

async fn handler(args: &[String]) -> Result<Vec<Resultado>> {
    // 0 -> vmm ; 1 -> providers ; 2 -> [provider] ; 3 -> models; 4 -> [model];
    if args.len() == 1 {
        println!("Uso: vmm <accion> [<opciones>]");
        return Err(anyhow::anyhow!("Argumentos insuficientes"));
    }
    let first_arg = &args[1];

    match first_arg.as_str() {
        "providers" => {
            let providers = get_providers().await.unwrap();
            if args.len() == 2 {
                let result: Vec<Resultado> =
                    providers.keys().cloned().map(Resultado::String).collect();
                return Ok(result);
            }
            let second_arg = &args[2];
            let provider = second_arg.as_str();
            {
                for (k, v) in providers {
                    if k == provider {
                        if args.len() == 3 {
                            return Ok(vec![Resultado::Provider(v)]);
                        }
                        if args[3] == "models" {
                            if args.len() == 4 {
                                return Ok(v
                                    .models
                                    .values()
                                    .cloned()
                                    .map(Resultado::Model)
                                    .collect());
                            }
                            let fourth_arg = &args[4];
                            let model = fourth_arg.as_str();
                            for (mk, mv) in v.models {
                                if mk == model {
                                    return Ok(vec![Resultado::Model(mv)]);
                                }
                            }
                            return Err(anyhow::anyhow!("Modelo no encontrado: {}", model));
                        } else {
                            return Err(anyhow::anyhow!("Commando desconocido: {}", args[3]));
                        }
                    }
                }
                Err(anyhow::anyhow!("Provider no encontrado: {}", provider))
            }
        }
        "update" => {
            let mut vcv_vendors = get_vc_vendors()?;
            let providers = get_providers().await?;
            update_vsc_vendors(&providers, &mut vcv_vendors)?;
            let vcv_json = format!(
                "/home/{}/.config/Code/User/chatLanguageModels.json",
                env::var("USER").unwrap()
            );
            std::fs::write(
                vcv_json,
                serde_json::to_string_pretty(&vcv_vendors)
                    .context("Fallo al serializar los proveedores")?,
            )
            .context("Fallo al escribir el archivo chatLanguageModels.json")?;
            Ok(vec![Resultado::String(
                "Actualización completada con éxito".to_string(),
            )])
        }
        _ => Err(anyhow::anyhow!("Accion desconocida")),
    }
}

impl fmt::Display for Resultado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Resultado::String(s) => write!(f, "{}", s),
            Resultado::Provider(p) => match p.api {
                Some(ref api) => {
                    write!(
                        f,
                        "{}\nID: {}\nApi type: {}\nModels: {}\nUrl: {}",
                        p.name,
                        p.id,
                        p.npm,
                        p.models.len(),
                        api
                    )
                }
                None => {
                    write!(
                        f,
                        "{}\nID: {}\nApi type: {}\nModels: {}",
                        p.name,
                        p.id,
                        p.npm,
                        p.models.len()
                    )
                }
            },
            Resultado::Model(m) => write!(
                f,
                "{}\nID: {}\nReasoning: {}\nTool call: {}\nContext limit: {}\nOutput limit: {}\n Reasoning options: {}",
                m.name,
                m.id,
                m.reasoning,
                m.tool_call,
                m.limit.context,
                m.limit.output,
                serde_json::to_string_pretty(&m.reasoning_options)
                    .unwrap_or_else(|_| "Error".into())
            ),
        }
    }
}

fn get_vc_vendors() -> Result<VCVendors> {
    let vcv_json = format!(
        "/home/{}/.config/Code/User/chatLanguageModels.json",
        env::var("USER").unwrap()
    );
    let file_content = std::fs::read_to_string(vcv_json)
        .context("Fallo al leer el archivo chatLanguageModels.json")?;
    let vendors: VCVendors = serde_json::from_str(&file_content)
        .context("Fallo al parsear el archivo chatLanguageModels.json")?;
    Ok(vendors)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    let result = handler(&args).await.unwrap();
    for item in result {
        println!("{}", item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_get_providers() {
        let providers = get_providers().await.unwrap();
        assert!(!providers.is_empty());
    }

    #[tokio::test]
    async fn test_handler_providers() {
        let args = vec!["vmm".to_string(), "providers".to_string()];
        let result = handler(&args).await;
        assert!(result.is_ok());
        let result = result.unwrap();
        assert!(!result.is_empty());
    }

    #[tokio::test]
    async fn test_handler_unknown_provider() {
        let args = vec![
            "vmm".to_string(),
            "providers".to_string(),
            "unknown_provider".to_string(),
        ];
        let result = handler(&args).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_handler_known_provider() {
        let args = vec![
            "vmm".to_string(),
            "providers".to_string(),
            "nvidia".to_string(),
        ];
        let result = handler(&args).await;
        assert!(result.is_ok());
    }

    #[test]
    fn test_get_vc_vendors() {
        let vendors = get_vc_vendors().unwrap();
        assert!(!vendors.is_empty());
    }
}
