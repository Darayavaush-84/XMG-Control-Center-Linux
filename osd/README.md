# Avviso profilo su KDE 0.6.3

Quando cambi profilo con il tasto del notebook, su Plasma Wayland compare per due secondi il nome rilevato dal controller. Il riquadro segue lo schermo attivo, lascia passare mouse e tastiera e non occupa spazio sul desktop. I cambi confermati dal Control Center sono normalmente silenziosi. Il menu nella tray si aggiorna anche per le scelte esterne, senza aprire la finestra.

## Avvio

Plasma avvia `xmg-profile-osd` all’accesso tramite `/etc/xdg/autostart/xmg-profile-osd.desktop`. Puoi disattivarlo da **Impostazioni di sistema > Avvio automatico**. Il programma funziona con il tuo utente e accetta una sola istanza per sessione. La voce in `/usr/share/applications/xmg-profile-osd.desktop` identifica il componente per il portale desktop e rimane nascosta dal menu.

**Dopo un aggiornamento dalla 0.3.0**, riavvia sia il Control Center sia l’avviso, oppure esci da Plasma e rientra. Una vecchia istanza può rimanere attiva anche dopo l’aggiornamento dei file. La nuova app interrompe il comando se trova un avviso attivo che non conferma la richiesta. Quando l’avviso è assente, rimangono disponibili le scelte esplicite dell’app. La sincronizzazione con il tasto e le regole automatiche Linux richiedono l’avviso in esecuzione.

Per vedere un esempio senza cambiare il profilo esegui `/usr/bin/xmg-profile-osd --preview Enthusiast`. Puoi leggere la versione con `xmg-profile-osd --version`.

## Rilevamento dei cambi

Il firmware E20 cambia profilo indipendentemente dalla finestra. Sul modello verificato manca un evento affidabile per il tasto. Il componente riconosce le transizioni osservando il driver. Non intercetta la tastiera.

1. Ogni 275 ms controlla i due limiti di powercap. Una variazione anticipa la lettura del driver. Il nome mostrato proviene da `xmg_status`.
2. Due letture coerenti confermano il nuovo profilo. L’avvio, il cambio di alimentazione e la ripresa dopo una pausa lunga stabiliscono un nuovo riferimento, senza avvisi spuri. A regime, se i limiti concordano, il controllo periodico del driver avviene ogni 15 secondi.
3. Il Control Center comunica l’inizio e l’esito di ciascuna selezione con un identificatore sul socket privato della sessione. L’avviso conferma la ricezione di entrambe le fasi. I messaggi non possono comandare il controller. Le azioni già inviate non vengono ripetute se si perde la conferma finale.
4. Un cambio XMG confermato o una variazione della proprietà Linux `ActiveProfile` segnala alla tray di aggiornarsi. La notifica non avvia il Control Center se è stato chiuso con **Esci**.

Un altro programma che cambia direttamente il controller può essere scambiato per una pressione del tasto. In caso di pressioni molto ravvicinate può comparire solo l’ultimo stato stabile. Un PC o un driver non riconosciuto non producono avvisi.

## Sincronizzazione facoltativa

In **Alimentazione > Profili Linux**, l’opzione **Sincronizza con XMG** si applica al prossimo cambio hardware su alimentatore. Il valore iniziale è disattivato. Balanced ed Enthusiast richiedono Bilanciato, Overboost richiede Prestazioni. La preferenza risiede in `$XDG_CONFIG_HOME/xmg-control-center/sync-profiles`, di norma sotto `~/.config`.

Il componente attende 650 ms dalla conferma XMG. Prima di applicare la scelta rilegge l’alimentazione, la preferenza, il profilo del controller, lo stato automatico delle ventole, entrambi i limiti e il profilo Linux. Se mancano temporaneamente i limiti, può ricontrollarli per altri 2,5 secondi. Una scelta Linux più recente annulla la richiesta precedente. Nei profili personali la scelta Linux esplicita prevale anche dopo un’autenticazione lunga.

Il componente usa il servizio dei profili energetici tramite D-Bus. Dopo ogni invio ricontrolla `ActiveProfile` per un tempo limitato. Un esito incerto viene registrato nel diario utente e non causa un secondo invio. All’accesso, il ripristino delle impostazioni e il cambio XMG in base al carico si coordinano per evitare comandi sovrapposti.

## Cambio di alimentazione

**Cambia il profilo Linux con l’alimentazione** salva `supply-profiles` accanto a `sync-profiles`. La riga `v1` contiene un valore di attivazione 0 oppure 1 e i due nomi, prima alimentatore e poi batteria. Sono ammessi solo `power-saver`, `balanced` e `performance`. La regola è inizialmente disattivata.

Il primo campione stabilisce il riferimento. Un passaggio tra rete e batteria deve durare almeno 2,5 secondi. Dopo la sospensione, la stabilità si misura di nuovo. Un cambio XMG con sincronizzazione disattivata lascia in attesa la regola di alimentazione. Una nuova scelta manuale o una modifica alle preferenze annulla la decisione superata. All’accesso il ripristino consulta la stessa regola solo se hai abilitato la voce Linux.

## Compilazione e verifiche

Servono Qt 6 con D-Bus, LayerShellQt 6, un compilatore C++17 e CMake. Le prove tra processi richiedono anche Rust e `dbus-daemon`. Dalla cartella `linux` puoi compilare e verificare solo l’avviso.

```sh
cmake -S osd -B target/osd -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=ON
cmake --build target/osd --parallel 1
ctest --test-dir target/osd --output-on-failure
```

Le prove usano un controller simulato, un orologio controllabile, directory temporanee e un bus privato con servizi di prova. Il caso tra processi verifica lo scambio di conferme tra il client Rust e il ricevitore Qt. Le prove non richiedono una sessione KDE reale e non modificano i profili del computer.
