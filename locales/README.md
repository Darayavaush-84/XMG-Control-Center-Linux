# Aggiungere una lingua

I file JSON di questa cartella sono la fonte comune per interfaccia, messaggi Rust, tray e avviso KDE. Anche italiano e inglese usano questo formato. A ogni compilazione Cargo e CMake trovano automaticamente i cataloghi. Non ci sono elenchi di lingue da aggiornare a mano.

1. Crea un file `xx.json` sul modello di `en.json`. Il nome è il codice di lingua di due lettere minuscole.
2. In `name` scrivi il nome nativo. In `flag` indica il codice della bandiera presente in `ui/flags/xx.svg`. Puoi riutilizzare una bandiera o aggiungere un SVG autonomo. In `aliases` inserisci eventuali codici alternativi, senza duplicare altre lingue. Le varianti regionali vengono già ridotte al codice di base.
3. Traduci tutti i valori di `messages`. Conserva gli identificatori, i segnaposto tra graffe, gli spazi terminali richiesti e i nomi dei profili hardware. Usa testo semplice, senza HTML. I testi di interfaccia sono reperiti per identificatore dalla funzione `t`. Solo per un nuovo messaggio nativo Rust aggiungi anche l’identificatore in `src/i18n/messages.rs`.
4. Esegui `node --test tests/controls.test.cjs` dalla cartella linux e poi `./install.sh --build`. La prova grafica facoltativa `node tests/browser.cjs` usa Playwright e prova automaticamente ogni catalogo.

La selezione automatica consulta, in ordine, LC_ALL, LANGUAGE, LC_MESSAGES e LANG. Usa la prima variabile non vuota. Negli elenchi separati da due punti viene scelta la prima lingua disponibile. C, POSIX e le preferenze prive di corrispondenza usano l’inglese. Il valore persistente `system` conserva la selezione automatica. I codici `no` e `nn` sono associati all’unica traduzione norvegese, bokmål.
