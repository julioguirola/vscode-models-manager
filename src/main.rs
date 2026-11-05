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

/// Lee una línea de stdin mostrando un prompt.
fn read_line(prompt: &str) -> std::io::Result<String> {
    print!("{}", prompt);
    std::io::stdout().flush()?;
    let mut linea = String::new();
    std::io::stdin().lock().read_line(&mut linea)?;
    Ok(linea.trim().to_string())
}

/// Filtra los modelos de un proveedor según uno o varios patrones separados por coma.
///
/// - Omite modelos con status "deprecated".
/// - Busca tanto por ID como por nombre del modelo.
/// - Comparación case insensitive.
/// - Soporta comodines `*`:
///   - `*id`   -> termina con `id`
///   - `id*`   -> empieza con `id`
///   - `*id*`  -> contiene `id`
///   - `id`    -> coincidencia exacta
fn filter_models<'a>(models: &'a HashMap<String, Model>, patrones: &str) -> Vec<&'a Model> {
    let mut encontrados: Vec<&'a Model> = Vec::new();
    let mut vistos: HashMap<&str, bool> = HashMap::new();
    let lower_patrones: Vec<String> = patrones
        .split(',')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect();

    if lower_patrones.is_empty() {
        return encontrados;
    }

    for (id, modelo) in models {
        // Omitir modelos deprecated
        if let Some(status) = &modelo.status
            && status == "deprecated"
        {
            continue;
        }

        // Evitar duplicados
        if vistos.contains_key(id.as_str()) {
            continue;
        }

        let id_lower = id.to_lowercase();
        let nombre_lower = modelo.name.to_lowercase();

        let coincide = lower_patrones.iter().any(|patron| {
            match_id_or_name(&id_lower, patron) || match_id_or_name(&nombre_lower, patron)
        });

        if coincide {
            vistos.insert(id.as_str(), true);
            encontrados.push(modelo);
        }
    }

    encontrados
}

/// Indica si un ID o nombre (ya en minúsculas) coincide con un patrón (ya en minúsculas).
///
/// Soporta los siguientes comodines con `*`:
/// - `*id`   -> termina con `id`
/// - `id*`   -> empieza con `id`
/// - `*id*`  -> contiene `id`
/// - `id`    -> coincidencia exacta
fn match_id_or_name(value: &str, patron: &str) -> bool {
    let starts_star = patron.starts_with('*');
    let ends_star = patron.ends_with('*');
    let core = patron.trim_matches('*');

    if core.is_empty() {
        return true;
    }

    match (starts_star, ends_star) {
        (true, true) => value.contains(core),
        (true, false) => value.ends_with(core),
        (false, true) => value.starts_with(core),
        (false, false) => value == core,
    }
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

    // 3. Mostrar modelos disponibles (sin deprecated)
    println!("\nModelos disponibles en {}:", proveedor.name);
    for (id, modelo) in &proveedor.models {
        if let Some(status) = &modelo.status
            && status == "deprecated"
        {
            continue;
        }
        println!("  {} - {}", id, modelo.name);
    }

    // 4. Pedir el/los modelos con notación wildcard
    let entrada = read_line(
        "\nIntroduce el ID o nombre del modelo, o un patrón con * (varios separados por coma): ",
    )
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
    fn test_match_id_or_name_exact() {
        assert!(match_id_or_name("nvidia/llama-3.1", "nvidia/llama-3.1"));
        assert!(!match_id_or_name("nvidia/llama-3.1", "nvidia/llama-3"));
    }

    #[test]
    fn test_match_id_or_name_starts_with() {
        assert!(match_id_or_name("nvidia/llama-3.1", "nvidia*"));
        assert!(!match_id_or_name("meta/llama-3.1", "nvidia*"));
    }

    #[test]
    fn test_match_id_or_name_ends_with() {
        assert!(match_id_or_name("nvidia/llama-3.1", "*llama-3.1"));
        assert!(!match_id_or_name("nvidia/nemotron", "*llama-3.1"));
    }

    #[test]
    fn test_match_id_or_name_contains() {
        assert!(match_id_or_name("nvidia/llama-3.1", "*llama*"));
        assert!(!match_id_or_name("meta/llama-3.1", "*nemotron*"));
    }

    #[test]
    fn test_match_id_or_name_wildcard_only() {
        assert!(match_id_or_name("cualquier/id", "*"));
    }

    #[test]
    fn test_match_id_or_name_case_insensitive() {
        // Ambos parámetros ya pasados en minúsculas (como lo hace filter_models internamente)
        assert!(match_id_or_name("nvidia/llama-3.1", "nvidia/llama-3.1"));
        assert!(match_id_or_name("nvidia/llama-3.1", "*llama*"));
        assert!(match_id_or_name("nvidia/llama-3.1", "nvidia*"));
        assert!(match_id_or_name("nvidia/llama-3.1", "*llama-3.1"));
    }

    #[test]
    fn test_filter_models_excludes_deprecated() {
        let mut models: HashMap<String, Model> = HashMap::new();
        models.insert(
            "nvidia/llama-3.1".to_string(),
            Model {
                id: "nvidia/llama-3.1".to_string(),
                name: "Llama 3.1".to_string(),
                reasoning: false,
                tool_call: false,
                limit: ModelLimit {
                    context: 4096,
                    output: 2048,
                },
                reasoning_options: None,
                status: None,
            },
        );
        models.insert(
            "nvidia/old-model".to_string(),
            Model {
                id: "nvidia/old-model".to_string(),
                name: "Old Model".to_string(),
                reasoning: false,
                tool_call: false,
                limit: ModelLimit {
                    context: 2048,
                    output: 1024,
                },
                reasoning_options: None,
                status: Some("deprecated".to_string()),
            },
        );

        let resultado = filter_models(&models, "*");
        assert_eq!(resultado.len(), 1);
        assert_eq!(resultado[0].id, "nvidia/llama-3.1");
    }

    #[test]
    fn test_filter_models_matches_by_name() {
        let mut models: HashMap<String, Model> = HashMap::new();
        models.insert(
            "nvidia/llama-3.1".to_string(),
            Model {
                id: "nvidia/llama-3.1".to_string(),
                name: "Llama Grande".to_string(),
                reasoning: false,
                tool_call: false,
                limit: ModelLimit {
                    context: 4096,
                    output: 2048,
                },
                reasoning_options: None,
                status: None,
            },
        );

        // Buscar por nombre con wildcard
        let resultado = filter_models(&models, "*grande*");
        assert_eq!(resultado.len(), 1);
        assert_eq!(resultado[0].id, "nvidia/llama-3.1");

        // Buscar por nombre exacto case insensitive
        let resultado = filter_models(&models, "llama grande");
        assert_eq!(resultado.len(), 1);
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
