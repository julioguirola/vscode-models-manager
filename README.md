# vmm - VS Code Models Manager

Herramienta CLI que genera la entrada JSON de modelos de lenguaje para el archivo `chatLanguageModels.json` de VS Code a partir del catálogo de [models.dev](https://models.dev).

## ¿Qué hace?

Descarga el catálogo de proveedores y modelos de `https://models.dev/api.json` (guardado en caché en `~/.cache/vmm/models.json` durante 24 horas), te permite elegir un proveedor y uno o varios modelos, e imprime en consola un array JSON listo para copiar y pegar en el array `chatLanguageModels` del archivo `chatLanguageModels.json` de VS Code.

## Antes de empezar: configura el proveedor en VS Code

1. Abre VS Code.
2. Ve a la configuración y agrega el proveedor de modelos que quieres usar (puede ser un proveedor personalizado/custom o uno de los que trae VS Code).
3. Agrega la API key de ese proveedor en la configuración de VS Code y guarda los cambios.

## Paso a paso: agregar modelos a VS Code

1. **Compila el programa** (si aún no lo has hecho):

```bash
cargo build --release
```

El binario resultante se encuentra en `target/release/vmm`.

2. **Ejecuta el programa**:

```bash
./target/release/vmm
```

También puedes usar `cargo run --release`.

3. **Selecciona el proveedor**: el programa muestra la lista de proveedores disponibles con su ID, nombre y cantidad de modelos. Escribe el **ID** del proveedor que configuraste en VS Code y presiona Enter.

4. **Selecciona los modelos**: se listan los modelos disponibles de ese proveedor (se omiten los marcados como obsoletos/deprecated). Escribe el ID o nombre del modelo que quieres agregar y presiona Enter. Soporta:

   - Coincidencia exacta: `provider/model-3.1`
   - Varios modelos separados por comas: `model-3.1, model-2`
   - Comodines `*`:
     - `provider*` — empieza por
     - `*model` — termina con
     - `*model*` — contiene

   La búsqueda no distingue mayúsculas de minúsculas y busca tanto en el ID como en el nombre del modelo.

5. **Copia la salida**: el programa imprime un array JSON con los modelos en el formato de VS Code. El campo `url` se toma de la URL de API del proveedor:

```json
[
  {
    "id": "provider/model-3.1",
    "name": "model 3.1",
    "url": "https://api.provider.com/v1",
    "toolCalling": true,
    "vision": true,
    "thinking": true,
    "maxInputTokens": 128000,
    "maxOutputTokens": 4096
  }
]
```

6. **Pégalo en el archivo de VS Code**: abre el archivo `chatLanguageModels.json` de VS Code y pega los objetos JSON dentro del array `chatLanguageModels`:

   - Linux: `~/.config/Code/User/chatLanguageModels.json`
   - macOS: `~/Library/Application Support/Code/User/chatLanguageModels.json`
   - Windows: `%APPDATA%\Code\User\chatLanguageModels.json`
   - VSCodium: reemplaza `Code` por `VSCodium` en las rutas anteriores.

   Ejemplo del archivo:

```json
{
  "name": "Provider",
  "vendor": "customendpoint",
  "apiKey": "${input:chat.lm.secret.-273c2d50}",
  "apiType": "chat-completions",
  "models": [
    {
      "id": "provider/model-3.1",
      "name": "model 3.1",
      "url": "https://api.provider.com/v1",
      "toolCalling": true,
      "vision": true,
      "thinking": true,
      "maxInputTokens": 128000,
      "maxOutputTokens": 4096
    }
  ]
}
```

7. Guarda el archivo y reinicia VS Code si es necesario. Los modelos aparecerán en el selector de modelos de chat del editor.

## Estructura de datos

Los datos se obtienen de models.dev y se mapean a las siguientes estructuras:

- **Provider**: proveedor de modelos (id, nombre, paquete npm, URL de API, modelos)
- **Model**: modelo individual (id, nombre, razonamiento, tool calling, límites de contexto/salida, opciones de razonamiento, estado)
- **VCModel / VCVModel**: estructura del objeto que espera `chatLanguageModels.json` de VS Code

## Compilación y pruebas

```bash
cargo build --release   # compila en modo release
cargo test              # ejecuta los tests unitarios
```

El binario resultante se encuentra en `target/release/vmm`.

## Datos

La información de proveedores y modelos proviene de [models.dev](https://models.dev) (`https://models.dev/api.json`).
