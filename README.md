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
- `%LOCALAPPDATA%\EyeBreak\eyebreak.log`: registro mínimo (arranque, cierre,
  errores y acciones del motor). Rota a `eyebreak.old.log` al llegar a 256 KB.

El panel incluye la opción **Iniciar con Windows**, que usa el valor `EyeBreak`
en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Solo puede haber una
instancia en ejecución: abrir una segunda copia no hace nada.

## Licencia

MIT. Consulta [LICENSE](LICENSE).
