use anyhow::{Context, Result};
use reqwest::get;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const API_URL: &str = "https://models.dev/api.json";

#[derive(Deserialize, Serialize, Debug)]
struct Provider {
    id: String,
    npm: String,
    name: String,
    models: HashMap<String, Model>,
    api: Option<String>,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
struct Model {
    id: String,
    name: String,
    reasoning: bool,
    tool_call: bool,
    limit: ModelLimit,
    reasoning_options: Option<Vec<ReasoningOptions>>,
    status: Option<String>,
}

#[derive(Serialize, Debug, Clone)]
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

#[derive(Deserialize, Serialize, Debug, Clone)]
struct ReasoningOptions {
    #[serde(rename = "type")]
    tipo: String,
    values: Option<Vec<Option<String>>>,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
struct ModelLimit {
    context: u32,
    output: u32,
}

/// Ruta del directorio de caché: ~/.cache/vmm/
fn cache_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("No se pudo encontrar el directorio home")?;
    Ok(home.join(".cache").join("vmm"))
}

/// Ruta del archivo de caché: ~/.cache/vmm/models.json
fn cache_file() -> Result<PathBuf> {
    Ok(cache_dir()?.join("models.json"))
}

/// Tiempo de vida del caché: 1 día
const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Devuelve el tiempo actual en segundos desde UNIX_EPOCH
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Devuelve el tiempo de modificación del archivo de caché en segundos, o 0 si no existe
fn cache_mtime_secs() -> u64 {
    match fs::metadata(cache_file().unwrap_or_else(|_| PathBuf::new())) {
        Ok(meta) => match meta.modified() {
            Ok(t) => match t.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_secs(),
                Err(_) => 0,
            },
            Err(_) => 0,
        },
        Err(_) => 0,
    }
}

/// Intenta leer y parsear el caché desde ~/.cache/vmm/models.json
fn read_cache() -> Result<HashMap<String, Provider>> {
    let content = fs::read_to_string(cache_file()?).context("Fallo al leer el archivo de caché")?;
    let providers: HashMap<String, Provider> =
        serde_json::from_str(&content).context("Fallo al parsear el caché")?;
    Ok(providers)
}

/// Guarda los proveedores en el caché ~/.cache/vmm/models.json
fn write_cache(providers: &HashMap<String, Provider>) -> Result<()> {
    let dir = cache_dir()?;
    fs::create_dir_all(&dir).context("Fallo al crear el directorio de caché")?;
    let content =
        serde_json::to_string_pretty(providers).context("Fallo al serializar el caché")?;
    fs::write(cache_file()?, content).context("Fallo al escribir el archivo de caché")?;
    Ok(())
}

async fn get_providers() -> Result<HashMap<String, Provider>> {
    // Si el caché existe y no ha expirado (menos de 24h), usarlo
    if cache_mtime_secs() > 0 && (now_secs() - cache_mtime_secs()) < CACHE_TTL.as_secs() {
        return read_cache();
    }

    // Descargar desde la API
    let providers: HashMap<String, Provider> = get(API_URL)
        .await?
        .json::<HashMap<String, Provider>>()
        .await
        .context("Fallo al obtener proveedores")?;

    // Guardar en caché
    write_cache(&providers).context("Fallo al guardar el caché")?;

    Ok(providers)
}

/// Indica si un ID de modelo coincide con un patrón.
///
/// Soporta los siguientes comodines con `*`:
/// - `*id`   -> termina con `id`
/// - `id*`   -> empieza con `id`
/// - `*id*`  -> contiene `id`
/// - `id`    -> coincidencia exacta
fn matches_pattern(id: &str, pattern: &str) -> bool {
    let starts_star = pattern.starts_with('*');
    let ends_star = pattern.ends_with('*');
    let core = pattern.trim_matches('*');

    if core.is_empty() {
        return true;
    }

    match (starts_star, ends_star) {
        (true, true) => id.contains(core),
        (true, false) => id.ends_with(core),
        (false, true) => id.starts_with(core),
        (false, false) => id == core,
    }
}

/// Lee una línea de stdin mostrando un prompt.
fn read_line(prompt: &str) -> std::io::Result<String> {
    print!("{}", prompt);
    std::io::stdout().flush()?;
    let mut linea = String::new();
    std::io::stdin().lock().read_line(&mut linea)?;
    Ok(linea.trim().to_string())
}

/// Filtra los modelos de un proveedor según uno o varios patrones separados por coma.
fn filter_models<'a>(models: &'a HashMap<String, Model>, patrones: &str) -> Vec<&'a Model> {
    let mut encontrados: Vec<&'a Model> = Vec::new();
    let mut vistos: HashMap<&str, bool> = HashMap::new();

    for patron in patrones.split(',') {
        let patron = patron.trim();
        if patron.is_empty() {
            continue;
        }
        for (id, modelo) in models {
            if matches_pattern(id, patron) && !vistos.contains_key(id.as_str()) {
                vistos.insert(id.as_str(), true);
                encontrados.push(modelo);
            }
        }
    }

    encontrados
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    // 1. Obtener proveedores desde la API
    let providers = get_providers().await?;

    // 2. Listar proveedores y pedir al usuario que elija uno
    println!("Proveedores disponibles:");
    for (id, proveedor) in &providers {
        println!(
            "  {} - {} ({} modelos)",
            id,
            proveedor.name,
            proveedor.models.len()
        );
    }

    let provider_id =
        read_line("\nSelecciona el ID del proveedor: ").context("Fallo al leer la entrada")?;
    let proveedor = providers
        .get(&provider_id)
        .with_context(|| format!("Proveedor no encontrado: {}", provider_id))?;

    // 3. Mostrar modelos disponibles
    println!("\nModelos disponibles en {}:", proveedor.name);
    for (id, modelo) in &proveedor.models {
        println!("  {} - {}", id, modelo.name);
    }

    // 4. Pedir el/los modelos con notación wildcard
    let entrada =
        read_line("\nIntroduce el ID del modelo o un patrón con * (varios separados por coma): ")
            .context("Fallo al leer la entrada")?;

    let url = proveedor.api.as_deref().unwrap_or("");
    let seleccionados = filter_models(&proveedor.models, &entrada);

    if seleccionados.is_empty() {
        println!("No se encontraron modelos que coincidan con: {}", entrada);
    } else {
        let json = serde_json::to_string_pretty(
            &seleccionados
                .iter()
                .map(|m| m.to_vsc_model(url))
                .collect::<Vec<VCModel>>(),
        )?;
        println!("{}", json);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_matches_pattern_exact() {
        assert!(matches_model("nvidia/llama-3.1", "nvidia/llama-3.1"));
        assert!(!matches_model("nvidia/llama-3.1", "nvidia/llama-3"));
    }

    #[test]
    fn test_matches_pattern_starts_with() {
        assert!(matches_model("nvidia/llama-3.1", "nvidia*"));
        assert!(!matches_model("meta/llama-3.1", "nvidia*"));
    }

    #[test]
    fn test_matches_pattern_ends_with() {
        assert!(matches_model("nvidia/llama-3.1", "*llama-3.1"));
        assert!(!matches_model("nvidia/nemotron", "*llama-3.1"));
    }

    #[test]
    fn test_matches_pattern_contains() {
        assert!(matches_model("nvidia/llama-3.1", "*llama*"));
        assert!(!matches_model("meta/llama-3.1", "*nemotron*"));
    }

    #[test]
    fn test_matches_pattern_wildcard_only() {
        assert!(matches_model("cualquier/id", "*"));
    }

    fn matches_model(id: &str, pattern: &str) -> bool {
        matches_pattern(id, pattern)
    }

    #[test]
    fn test_to_vsc_model() {
        let modelo = Model {
            id: "nvidia/llama-3.1".to_string(),
            name: "Llama 3.1".to_string(),
            reasoning: true,
            tool_call: true,
            limit: ModelLimit {
                context: 128000,
                output: 4096,
            },
            reasoning_options: None,
            status: None,
        };
        let vcm = modelo.to_vsc_model("https://api.nvidia.com");
        assert_eq!(vcm.id, "nvidia/llama-3.1");
        assert_eq!(vcm.name, "Llama 3.1");
        assert_eq!(vcm.url, "https://api.nvidia.com");
        assert!(vcm.tool_calling);
        assert!(vcm.vision);
        assert!(vcm.thinking);
        assert_eq!(vcm.max_input_tokens, 128000);
        assert_eq!(vcm.max_output_tokens, 4096);
        assert_eq!(vcm.supports_reasoning_effort, None);
    }
}
