# Eye Break

Recordatorios de descanso visual para Windows: ligeros, discretos y sin robar el foco.

Estado: **en desarrollo**.

## Compilar

```powershell
cargo build --release
```

El binario queda en `target/release/eyebreak.exe`.

## Configuración

Haz clic izquierdo en el ícono de la bandeja para abrir el panel. Los cambios se
aplican al instante y se guardan en:

- `%APPDATA%\EyeBreak\settings.ini`: tiempos, sonido, esquina y opacidad del aviso.
- `%APPDATA%\EyeBreak\tips.txt`: un tip por línea con el formato `Categoría|texto`.
  Si el archivo falta, se usa la lista incluida en el binario.

## Licencia

MIT. Consulta [LICENSE](LICENSE).
