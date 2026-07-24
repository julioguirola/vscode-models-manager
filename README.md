# vmm - VS Code Models Manager

Herramienta CLI que actualiza el archivo de configuración de modelos de lenguaje de VS Code (`chatLanguageModels.json`) con la información más reciente de [models.dev](https://models.dev).

## ¿Qué hace?

Obtiene la lista de proveedores y modelos disponibles desde `https://models.dev/api.json` y permite consultarlos, compararlos contra el archivo de configuración local de VS Code (`~/.config/Code/User/chatLanguageModels.json`), y actualizarlo automáticamente para mantener sincronizados los modelos disponibles en el editor.

## Uso

```
vmm providers                          # Lista todos los proveedores disponibles
vmm providers <provider>               # Muestra información de un proveedor
vmm providers <provider> models        # Lista los modelos de un proveedor
vmm providers <provider> models <model> # Muestra información de un modelo específico
vmm update                             # Actualiza chatLanguageModels.json con los datos más recientes
```

## Estructura de datos

Los datos se obtienen de models.dev y se mapean a las siguientes estructuras:

- **Provider**: Proveedor de modelos (id, nombre, tipo de API, modelos)
- **Model**: Modelo individual (id, nombre, soporte de razonamiento, tool calling, límites de contexto/salida, opciones de razonamiento)
- **VCVendor/VCVModel**: Estructura del archivo `chatLanguageModels.json` de VS Code

## Compilación

```bash
cargo build --release
```

El binario resultante se encuentra en `target/release/vmm`.
