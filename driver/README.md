# Driver XMG E20

Versione sperimentale 0.3.1 per XMG NEO (CML/E20), scheda NB02 GMxMPxW, BIOS N.1.06, EC 1.18, progetto 15. Il driver si associa all’interfaccia WMI BC verificata. Non abbina per somiglianza altri modelli o firmware e non attiva alcun profilo al caricamento. Non caricare due driver che gestiscono lo stesso controller.

Il firmware può presentare Balanced all’avvio come `0xB0`. Dalla versione 0.2.0 il modulo riconosce questo valore soltanto con byte adiacente `0x6C` e con i limiti di 35 e 60 W letti nel controller. I valori incoerenti e la variante con bit di aumento forzato vengono rifiutati. Il driver non invia mai `0xB0` come comando.

## Installazione

Seguire INSTALL.md nella cartella principale. L’opzione `--driver` compila il modulo per il kernel corrente prima di procedere. DKMS lo ricompila in occasione degli aggiornamenti. Installare gli header di ogni kernel utilizzato. Il caricamento è previsto al riavvio tramite modules-load.d, con `controls=1` in modprobe.d. Per usare solo i sensori, l’amministratore può creare un file /etc/modprobe.d/xmg-e20.conf con `options xmg_e20 controls=0` e riavviare.

## Autorizzazioni

La sessione locale attiva dell’utente registrato in /etc/xmg-e20.user può chiedere a polkit di selezionare un profilo o commutare la barra LED. Il file è di root e contiene una sola riga UID:nome. L’utente può anche comunicare lo stato della luce ITE tramite `e20-lightbar`. Anche altri processi della stessa sessione possono chiedere queste operazioni. I comandi risiedono in /usr/lib/xmg-control-center. Dalla 0.3.0 il modulo non consente l’attivazione forzata delle ventole. I comandi avanzati passano da `e20-advanced` con conferma amministrativa. Non esiste una regola polkit senza password per questo eseguibile. Il driver non scrive watt o tensioni.

## Profili e compatibilità

`xmg_command` richiede `controls=1` e `CAP_SYS_ADMIN`. Accetta esclusivamente il profilo di partenza e quello richiesto, separati da due punti, per esempio `balanced:enthusiast`. Sono ammessi `balanced`, `enthusiast` e `overboost`. Il modulo controlla l’alimentatore, la disponibilità del controller e il profilo sotto la stessa esclusione usata per l’invio. Ricontrolla il byte grezzo anche dopo una verifica dei limiti di B0. Una variazione osservata interrompe il comando. Il tasto fisico e il firmware sono indipendenti da questo blocco. Una pressione successiva all’ultima lettura può ancora coincidere con l’invio.

Il programma di supporto passa il valore atteso anche in caso di ripristino. Una scelta diversa rilevata durante l’assestamento annulla il ripristino. Dopo una risposta incerta il comando non viene ripetuto con il vecchio protocollo. Le versioni 0.2.0 e 0.2.1 già caricate ricevono ancora il solo nome richiesto, con una verifica aggiuntiva in spazio utente. Solo con quelle versioni è possibile interrompere un precedente aumento forzato delle ventole. Dalla 0.3.0 il bit di aumento resta rilevabile come `external`.

## Diagnostica

Controllare `dkms status`, `modinfo xmg_e20` e `xmg-control-center --diagnose`. La compilazione riuscita non garantisce il caricamento con Secure Boot. Il rilevatore in observe/ è solo codice diagnostico, escluso dall’installazione.

### Statistiche WMI

Dal modulo 0.3.1, `xmg_stats` espone un campione coerente in sola lettura. I valori sono cumulativi dal collegamento del driver e rimangono in RAM durante la sospensione. La lettura non esegue transazioni e non incrementa i contatori. Usa lo stesso mutex, quindi può attendere un’operazione già in corso.

* Il formato `v1` riporta `reads` e `writes` per tutte le operazioni WMI tentate, comprese quelle fallite. `errors` conta gli errori del trasporto, le risposte di lettura non valide e gli echi di scrittura difformi. I rifiuti prima dell’invio e le differenze fra valori attesi e riletti non sono errori del trasporto.
* `wire_ns` e `wire_peak_ns` riportano somma e massimo dei tempi delle singole transazioni. `locks`, `wait_ns` e `wait_peak_ns` misurano il numero di acquisizioni del mutex, la somma e il massimo delle attese. Il tempo è monotono ed esclude il sonno. Una richiesta può comprendere più transazioni.
* `retries` conta i nuovi tentativi del watchdog dopo un rilascio fallito. `recoveries` conta quelli riusciti. Il primo rilascio e le richieste manuali restano distinti. L’esito dell’ultima prova si legge in `xmg_curve_event`.

### Attributi di lettura

I nuovi attributi sono in sola lettura e si trovano sul dispositivo collegato al driver WMI xmg-e20. Non accettano indirizzi forniti dall’utente. In `xmg_status` il campo ventole può ora contenere `curve` durante la prova o il ripristino.

* `xmg_telemetry` restituisce una riga v1 con stato grezzo, ACIC, bit applicativo e di segnalazione, PL1 e PL2, famiglia e variante, temperature, gradini, richieste, obiettivo, contatori e due letture RPM. La lettura fa fino a 27 operazioni WMI su coppie di byte. Un cambio osservabile di progetto, stato, alimentazione o limiti scarta il campione. Una transizione che torna al punto di partenza tra due letture potrebbe sfuggire. Limiti e profilo grezzi, compreso B0, non autorizzano comandi. I campi `gpu_misses` e `gpu_skip` riportano rispettivamente il contatore 069D e il solo bit 3 di 045B (GC6I). La temperatura EC è filtrata. Il ramo GPU può mantenere l’ultimo valore, saltare la lettura o sostituirla con 32 al raggiungimento del conteggio 10. Gli indicatori si leggono in sequenza e sono indizi sulla validità del dato. Per il secondo percorso termico si leggono anche 0620, 0626, 0874 e 087C. L’aggregato 045C è il secondo byte della lettura a 045B. Questi dati non modificano le verifiche di coerenza né la disponibilità dei comandi.
* `xmg_battery_info` restituisce i valori EC XIF1, XIF2 e CYCN. Richiede BPST e BSOK validi, ricontrolla la coppia delle capacità e scarta valori mancanti o sentinelle. Fino a nove letture. CYCN a 65535 viene mostrato come non disponibile.
* `xmg_lightbar_info` distingue off, fixed, sequence e conditional con la stessa lettura già usata per lo stato della barra. Si applicano gli stessi requisiti di alimentazione e supporto. Gli helper continuano a usare xmg_lightbar.

I primi due attributi limitano l’avvio di letture dello stesso tipo a una ogni tre secondi. Il controllo dei tempi avviene dopo ogni chiamata WMI. A due secondi si interrompe la sequenza, senza poter cancellare una chiamata già in corso. Il mutex del driver serializza gli accessi. La diagnostica estesa si ferma durante una prova della curva, il recupero e la sospensione. La pagina diagnostica non imposta il bit applicativo né utilizza i registri delle uscite fisiche.

### Campione della finestra e hwmon

`xmg_monitor` è in sola lettura. Una riga come `v1|balanced auto rw|2067 2055|idle|v1 cpu 422 1 0` raccoglie lo stato, i due giri in ordine, la prova e l’evento di ripristino. Il modulo legge la modalità prima e dopo i due contagiri, controlla il contesto di alimentazione e scarta coppie sopra 12.000 giri/min o raccolte in un secondo o più. Le letture WMI sono sequenziali. Un cambiamento che si annulla fra due letture può sfuggire. Il monitor non autorizza alcuna scrittura. `xmg_status` interroga sempre il controller.

Il dispositivo `xmge20` pubblica `fan1_input`, `fan2_input`, `temp1_input` e `temp2_input` con le relative etichette. Le temperature CPU e GPU sono quelle filtrate dall’EC, in millesimi di grado Celsius. I campioni accettati vanno da 1 a 125 °C. Sul canale GPU il modulo verifica anche il bit GC6I e il contatore di mancate risposte prima e dopo il valore. Questi controlli non garantiscono la freschezza della sorgente. Nessuna interrogazione diretta della GPU. Le temperature hwmon sono sospese durante la prova di una curva o il recupero.

Coppia dei giri e temperature dispongono di una cache di un secondo, separata dai controlli dei comandi. Un errore di trasporto, una scrittura anche incerta, una modalità diversa rilevata in `xmg_status` o la sospensione invalidano i dati. Un campione hwmon privo di profilo non viene usato come campione della finestra.

Per le verifiche offline eseguire `python3 -B -m unittest discover -s driver` dalla radice del progetto. Il test C compila il raccoglitore usato dal modulo con un lettore simulato, verifica la sequenza degli indirizzi, il formato dei valori, gli errori intermedi, i cambi concorrenti, il limite temporale e il mancato accesso durante il blocco.

## Comandi sperimentali

L’attributo `xmg_curve_check` è accessibile in lettura. Controlla il contesto EC e restituisce `ready`, `ac`, `busy`, `balanced`, `limits`, `warm`, `sensor`, `layout` o `readonly`. I problemi di trasporto vengono restituiti come errori. Le letture sono distanziate di almeno tre secondi. Nessun risultato autorizza una scrittura successiva. L’app e il comando amministrativo confrontano anche le due limitazioni CPU pubblicate da Linux.

Le scritture su `xmg_curve` e `xmg_bar_style` richiedono `controls=1` e `CAP_SYS_ADMIN`. La riga in ingresso ha lunghezza fissa e può essere terminata da LF. Il comando utente ammette solo parole complete o cifre esadecimali minuscole. I registri sono fissi nel modulo. Il firmware 1.18 del controller legge due byte e scrive il solo primo byte nel ramo esaminato del secondo banco. La richiesta conserva anche il byte adiacente. Ogni modifica richiede controllo del valore di partenza, risposta coerente e rilettura.

### Inattività della tastiera

Sul modello verificato, solo l’amministratore può leggere `xmg_keyboard_idle`. Il campo `ticks` è il contatore a 16 bit di A722, con byte alto a 08A5, letto in ordine inverso rispetto alla coppia WMI. Il campo `index` proviene da 0826 e non misura la luminosità USB. Il contatore indica l’inattività, non il contenuto dei tasti. L’interfaccia grafica non lo interroga.

L’attributo `xmg_keyboard_keepawake` indica la scelta del driver (`off` o `on`), la modalità `readonly` o un arresto per errore (`error`). Le richieste `on` e `off` richiedono `controls=1` e CAP_SYS_ADMIN. L’helper amministrativo e20-advanced accetta `keyboard:on` e `keyboard:off` e gestisce soltanto l’opzione `keyboard_keepawake=1` in `/etc/modprobe.d/xmg-e20-keyboard.conf`. Non sovrascrive una configurazione estranea. Il parametro non attiva alcun comando in modalità di sola lettura.

Su alimentatore e senza controllo manuale delle ventole il driver controlla il contatore ogni 120 secondi. Fra 256 e 594 cicli, dopo una seconda lettura coerente, azzera solo il byte alto con una richiesta a indirizzo fisso. Verifica la risposta e rilegge la coppia. Non imposta il bit AP, non modifica la tabella delle ventole o l’indice di luminosità e non accende una luce spenta. Il timer può ripartire dal tempo residuo disabilitando l’opzione o scollegando l’alimentatore. Il lavoro viene interrotto per la sospensione e alla rimozione. Il controllo salta i campioni non utilizzabili. Una scrittura incerta ferma il lavoro fino a una nuova attivazione o al caricamento del modulo. Il parametro di avvio salvato non cambia per un errore a runtime.

Il limite di 600 deriva dal codice EC 1.18. Il tempo effettivo dipende dalla cadenza dell’EC. Nessuna garanzia di continuità in caso di errori WMI, attività concomitante, sospensione o ritardi del sistema. Il dispositivo ITE comunica la luminosità separatamente. Dopo conferma del comando USB, `xmg_keyboard_hint` accetta `dark` per sospendere il controllo o `normal` per riprenderlo. Serve un timer già abilitato e senza errori. Il segnale rimane in RAM e viene dimenticato alla ripresa o quando si riconfigura il timer. Non cambia la luminosità. In assenza del segnale il driver non deduce lo spegnimento dall’indice EC.

Sotto 256 cicli basta una lettura del contatore. Un errore transitorio prima dell’invio permette due verifiche dopo 5 e 15 secondi, poi il controllo torna a 120 secondi. Una scrittura incerta o un formato inatteso interrompe il controllo. Dopo la ripresa la prima verifica è prevista dopo cinque secondi se il timer è abilitato.

### Prova Balanced

* `xmg_curve` accetta `trial:` seguito da cinque byte esadecimali, uno per livello percentuale, oppure `restore`. In lettura indica `idle`, `active` seguito dai secondi residui e dai cinque livelli decimali, o `recovering`. Le prove sono circoscritte alla variante 1 o 2 delle famiglie 5B8F, 5B9F e 5BAF. Sono richiesti A0 o B0, byte adiacente 6C, limiti EC 35/60 W e alimentatore confermato da Linux e dal controller. Il controllo esclude aumento forzato, richiesta applicativa preesistente, segnalazioni di errore, valori aggiuntivi di potenza attivi, dati GPU mancanti o sospesi, CPU da 75 °C o GPU da 68 °C in su. Il driver controlla GC6I e il contatore delle mancate risposte prima e dopo il campione GPU, anche durante il controllo periodico. Le letture restano sequenziali.
* I minimi dei cinque gradini sono 30, 30, 36, 45 e 60. Il massimo comune è 65. L’ordine è non decrescente. L’EC usa il doppio dell’indice visualizzato nei byte 0743 fino a 0747. I valori iniziali sono conservati in RAM. L’attivazione del bit 0 di 0741 avviene per ultima. Il firmware può allora deviare il tasto dei profili verso un evento applicativo. Per questo la prova è temporanea, con una scadenza nominale a 30 secondi e senza ripristino all’accesso.
* Il lavoro differito del kernel ricontrolla lo stato a intervalli di circa un secondo più il tempo delle letture. Alla scadenza o con un controllo fallito, rilascia prima il bit applicativo e ripristina i dati di propria competenza. Un byte nel frattempo cambiato da un altro soggetto viene lasciato invariato. Con comunicazione incerta rimane `recovering` e il modulo riprova. Durante la prova e il recupero i profili, la barra e i campioni estesi sono bloccati. I due contagiri rimangono leggibili durante la prova attiva. Alla scadenza e durante il recupero, stato, monitor e letture hwmon restituiscono `EBUSY` per dare precedenza al rilascio. Restano leggibili `xmg_curve`, `xmg_curve_event` e `xmg_stats`. La sospensione richiede un ripristino riuscito, l’uscita tenta il ripristino fino a tre volte.
* La scadenza non è una garanzia in tempo reale. Errori persistenti, arresti del kernel e altri gestori hardware possono impedire il ripristino. La selezione del tasto fisico può rimanere sospesa. Se manca conferma del ritorno in automatico evitare altri comandi e riavviare. Non caricare contemporaneamente un altro gestore del controller.

### Ultimo rilascio della curva dalla 0.2.1

`xmg_curve_event` è un attributo facoltativo di sola lettura. Espone in RAM il motivo del primo tentativo di rilascio, il momento in secondi dall’avvio inclusa la sospensione, il numero di tentativi e lo stato pendente. La lettura non esegue transazioni WMI. Il modulo non conserva uno storico. All’avvio del modulo e all’inizio di una nuova regolazione restituisce `v1 none`.

La riga `v1 gpu 3512 2 0` significa che il primo rilascio è stato richiesto al secondo 3512 per la soglia GPU, con due tentativi e nessun ripristino ancora pendente. Un ultimo campo pari a 1 indica il recupero in corso. Il numero di tentativi comprende il primo e satura al massimo del contatore. Un nuovo tentativo conserva causa e istante originali.

| Valore | Significato |
|---|---|
| `expired`, `manual` | Scadenza nominale o richiesta esplicita di arresto |
| `suspend`, `exit` | Sospensione o arresto del driver |
| `cpu`, `gpu` | Limite termico rilevato dal controller |
| `power`, `profile`, `limits` | Alimentatore assente, modalità incompatibile o limiti cambiati |
| `sensor`, `table`, `guard` | Sensore indisponibile, tabella cambiata o altro requisito assente |
| `comm`, `timeout`, `start` | Comunicazione fallita, verifica troppo lenta o attivazione non confermata |

Il controllo finale include la verifica della tabella, una rilettura della modalità e la presenza dell’alimentatore. Con Balanced di avvio, il modulo rilegge la modalità anche dopo aver verificato i limiti. Ogni fase critica ha una finestra di due secondi. Il rilascio resta possibile a tempo scaduto e a batteria. Le letture sono sequenziali e una chiamata WMI già partita può durare più della finestra. Una verifica lenta può quindi interrompere o impedire una regolazione. L’esito segnala il rilascio dei dati ancora di competenza del modulo. I giri reali dipendono anche dai tempi e dall’isteresi del firmware.

L’app 0.6.3 e i comandi locali riconoscono i moduli 0.2.0, 0.2.1, 0.3.0 e 0.3.1. La diagnostica del rilascio è disponibile dalla 0.2.1. Anche con il comando aggiornato, il vecchio modulo mantiene le proprie verifiche fino al successivo caricamento. La versione installata su disco può differire da quella mostrata da `/sys/module/xmg_e20/version`.

La gestione di fabbrica rimane predefinita. Il preset Potenziata propone i valori 35, 40, 50, 60 e 65. Il grafico confronta separatamente le due richieste originali e avvisa se uno dei cinque punti è inferiore. Il firmware può mantenere le ventole in movimento anche al gradino zero. La regolazione rimane temporanea per tutti i preset, compreso quello personalizzato.

### Barra LED

`xmg_bar_style` restituisce `fixed`, `sequence`, `conditional` o `off` con i tre canali memorizzati in esadecimale. Accetta `rainbow` o `rgb:` con tre byte RGB, ciascuno da 0 a 36 e almeno uno positivo. Il comando accende la barra. Con la revisione 2, il driver seleziona l’effetto con il bit 7, azzera il solo bit 2 per accendere la luce e conserva i bit 0, 3 e 6 come letti. I rami condizionali o in transizione, segnalati dai bit 1, 4 e 5, restano esclusi. La lettura di controllo viene ripetuta prima di modificare ciascun canale. Per ogni modifica dello stile, il driver ricontrolla la rete dopo l’ultima lettura e applica una finestra di due secondi per byte. Il ripristino resta possibile a batteria. Il driver scrive prima i canali necessari e per ultimo il controllo. Su errore tenta di ripristinare i byte che risultano ancora di sua competenza. Non modifica il dispositivo USB della tastiera. Il solo interruttore rimane sul percorso precedente.

Il nuovo attributo di sola lettura `xmg_bar_details` restituisce una riga v1 con il byte di controllo in esadecimale, un flag di compatibilità con il comando, il tipo di effetto e i tre valori RGB memorizzati. Il flag indica solo la compatibilità della modalità. Gli altri controlli di alimentazione, autorizzazione e stato del controller restano attivi.

Gli indirizzi 0748 fino a 074B e l’ordine dei canali sono coerenti con il [driver Uniwill di Linux](https://raw.githubusercontent.com/torvalds/linux/master/drivers/platform/x86/uniwill/uniwill-acpi.c). Il limite 36 è una scelta prudenziale per la prima prova su questo telaio. Il ramo arcobaleno usa la sequenza interna e una propria scala. Il riscontro visivo precedente riguarda l’interruttore acceso e spento. La fedeltà dei colori, la luminosità e i tempi reali richiedono il notebook.

### Compilazione e verifiche

`driver/observe` è facoltativo, di sola lettura e condivide il trasporto WMI in `driver/e20/wmi_transport.h`. Conservare la disposizione delle due directory. Il pacchetto DKMS installa solo `xmg_e20`. I test C usano la logica di produzione con un trasporto simulato, compresi rifiuto delle richieste, letture interrotte, risposte perse dopo una scrittura e perdita dell’alimentatore. Queste prove non caricano moduli.

La suite Python compila anche `test_curves.c` con il controllo di profilo del modulo e il trasporto in RAM. Copre i due codici Balanced, le famiglie e le varianti ammesse, entrambi i sensori, il tempo di risposta, l’interferenza del tasto fisico e il recupero dopo errori ripetuti. Le prove usano valori sintetici e non richiedono privilegi amministrativi.
