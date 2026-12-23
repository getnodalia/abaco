La próxima versión trae las fechas a Script: momentos, duraciones y pasos de calendario, también en tablas, CSV y gráficas.

*The next version brings dates to Script: moments, durations and calendar steps, in tables, CSV files and plots too.*

## Español

### Novedades

- **Miniaturas en los archivos recientes:** Inicio muestra el diagrama, o las primeras líneas del documento, script o cuaderno. Se desactivan en Preferencias > Archivos.
- **Fechas y duraciones:** `datetime`, `duration` y las duraciones de calendario. `datetime(2024,1,31) + calmonths(1)` es el 29 de febrero.
- **Cuentas con fechas:** resta, ordena y compara; saca el año, la semana o el día del año; redondea con `dateshift` y mide con `between`.
- **Texto:** lee y escribe fechas con el formato que quieras (`uuuu-MM-dd HH:mm:ss`).
- **Tablas y CSV:** las fechas van en columnas y vuelven del archivo sin perder nada.
- **Gráficas:** los ejes muestran fechas y duraciones, y `datetick` convierte los números de serie.
- **Asistente de IA.** Su botón está en la barra superior. Pídele un cálculo, un script, un diagrama de bloques o un cuaderno: lo escribe, lo ejecuta, lee los resultados, mira las gráficas y corrige lo que falla.
- **Tú decides.** Cada paso se puede deshacer, y lo que cambies después se respeta. El asistente y los scripts que ejecuta no pueden abrir ni escribir archivos. Elige el proveedor o desactívalo en Preferencias, Asistente de IA.
- **Tus propios agentes.** Un agente compatible con MCP puede usar las mismas herramientas en la ventana abierta con `abaco --mcp`. Está desactivado hasta que lo permitas en Preferencias.

### Correcciones

- `histcounts` con un borde `NaN` y `datevec(1e308)` cerraban el programa o no terminaban nunca. Ahora dan un error.
- En los diagramas de bloques, las líneas de realimentación pasaban por detrás de los bloques. Ahora los rodean por debajo.
- Los nombres largos de los bloques se cortaban por los dos lados. Ahora terminan en «…».

### Notas

- No hay zonas horarias ni `timetable`. Un `.mat` no guarda fechas, y `save` te avisa; `.abd` sí.
- Deshacer un paso del asistente recupera el texto del script, pero no las variables que creó al ejecutarse.
- Las herramientas se han probado en la ventana real en Linux, pero no con un proveedor de IA real ni en macOS o Windows.

## English

### New

- **Pictures in the recent files:** Home shows the block diagram, or the first lines of the document, script or notebook. Preferences > Files turns them off.
- **Dates and durations:** `datetime`, `duration` and calendar durations. `datetime(2024,1,31) + calmonths(1)` is 29 February.
- **Arithmetic:** subtract, sort and compare; take the year, week or day of the year; round with `dateshift` and measure with `between`.
- **Text:** read and write dates in the format you choose (`uuuu-MM-dd HH:mm:ss`).
- **Tables and CSV:** dates go in columns and come back from the file without loss.
- **Plots:** axes show dates and durations, and `datetick` turns serial numbers into dates.
- **AI assistant.** Its button is in the top bar. Ask for a calculation, a script, a block diagram or a notebook: it writes it, runs it, reads the results, looks at the plots and corrects what fails.
- **You decide.** Each step can be undone, and what you change afterwards is respected. The assistant and the scripts it runs cannot open or write files. Choose the provider or turn it off in Preferences, AI assistant.
- **Your own agents.** An agent that speaks MCP can use the same tools in the open window with `abaco --mcp`. It is off until you allow it in Preferences.

### Fixes

- `histcounts` with a `NaN` edge and `datevec(1e308)` ended the program or never finished. They are now errors.
- In block diagrams, feedback lines passed behind the blocks. They now go round them, below.
- Long block names were cut at both ends. They now end in "…".

### Notes

- There are no time zones and no `timetable`. A `.mat` file does not keep dates, and `save` warns you; `.abd` does.
- Undoing a step of the assistant brings back the text of the script, but not the variables it made when it ran.
- The tools were tried in the real window on Linux, but not with a real AI provider, nor on macOS or Windows.
