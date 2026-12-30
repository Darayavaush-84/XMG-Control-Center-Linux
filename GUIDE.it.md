# XMG Control Center 0.6.3

Applicazione per XMG NEO 15 (CML/E20), scheda GMxMPxW, BIOS N.1.06 ed EC 1.18. Il programma funziona con i normali permessi della sessione Plasma. Le operazioni privilegiate passano dai comandi E20 dedicati. Il modulo distribuito è **0.3.1**. Le funzioni compatibili restano disponibili con i moduli 0.2.0, 0.2.1 e 0.3.0.

[Novità](CHANGELOG.md) · [Installazione e rimozione](INSTALL.md) · [Driver](driver/README.md) · [Avviso KDE](osd/README.md) · [Licenze](NOTICE)

## Avvio

All’accesso a KDE, **XMG Control Center** si avvia nell’area di notifica con la stessa icona del menu applicazioni. La finestra viene creata alla prima apertura. La **X** la nasconde se Plasma offre l’area di notifica. Il monitoraggio periodico della finestra si ferma fino alla riapertura. Nel menu dell’icona usa **Apri** per tornare alla finestra oppure **Esci** per terminare l’interfaccia. Puoi riaprirla anche dal menu applicazioni. Un secondo avvio riporta in primo piano l’istanza esistente.

In **Impostazioni di sistema > Avvio automatico** puoi disattivare la voce XMG Control Center. Il ripristino delle preferenze e l’avviso dei profili usano voci separate. Anche uscendo dall’interfaccia, il controllo dell’inattività della tastiera rimane affidato al driver. Il comando `xmg-control-center --tray` avvia solo l’icona e lascia invariata una finestra già aperta.

Su Arch Linux e CachyOS il pacchetto è `xmg-neo-e20-control-center`. Il pacchetto AUR `xmg-control-center` riguarda altri portatili. Vedi [aggiornamento dei pacchetti nativi](INSTALL.md#upgrading).

Cerca **XMG Control Center** nel menu di Plasma o avvia `xmg-control-center` da terminale. Aprire la finestra non modifica i profili. Puoi scegliere una pagina con `xmg-control-center --page prestazioni`. La tabella riporta i nomi accettati da `--page`.

| Sezione | Cosa puoi fare | Pagine |
| --- | --- | --- |
| Panoramica | Consultare il profilo XMG attivo, regolare lo schermo interno e controllare temperature e giri | `panoramica` |
| Prestazioni | Gestire profili, cambio automatico e Turbo Boost | `prestazioni`, `profili`, `turbo` |
| Raffreddamento | Osservare ventole e temperature, regolare la curva temporanea, confrontare le tabelle EC | `ventole`, `editor`, `curve` |
| Illuminazione | Regolare separatamente tastiera e barra LED | `illuminazione`, `barra` |
| Alimentazione | Scegliere i profili Linux e leggere la batteria | `energia`, `batteria`, `diagnosi` |
| Sistema | Consultare hardware, memoria, rete, dischi e letture del controller | `stato`, `ec` |
| Impostazioni | Cambiare tema e lingua, configurare avvio e accesso | `impostazioni`, `lingua`, `avvio` |

In **Impostazioni > Generali** si sceglie il tema scuro, chiaro o di sistema.

### Aggiornamenti

**Impostazioni > Generali > Aggiornamenti** verifica l’ultima release stabile di [XMG Control Center per Linux](https://github.com/Darayavaush-84/XMG-Control-Center-Linux/releases). Il controllo automatico è attivo inizialmente anche nella tray. Parte dopo un minuto e si ripete ogni 24 ore. Se la rete non è disponibile riprova dopo un’ora. Una nuova versione disponibile viene ricontrollata alla riapertura. Disattiva l’interruttore per usare solo **Controlla ora**. L’app non invia la configurazione hardware o le preferenze a GitHub.

Per una nuova versione l’app verifica la firma del manifesto con Cosign, legata al tag e al flusso di pubblicazione del progetto. Scegli **Novità su GitHub**, **Scarica per Arch** o **Scarica sorgenti**. L’archivio compare in `~/Downloads` solo se lo SHA-256 corrisponde al manifesto. L’app non sovrascrive i file presenti, non estrae il pacchetto e non richiede privilegi per controllare o scaricare. Un mancato riscontro della firma blocca il download. Per l’installazione segui [le istruzioni](INSTALL.md).

### Lingua

La scheda **Impostazioni > Lingua** si apre anche con `xmg-control-center --page lingua`. La scelta predefinita **Lingua del sistema** segue la sessione KDE. Le varianti regionali come `de_CH` e `fr_CA` usano la lingua di base. Se nessuna delle preferenze della sessione è supportata, l’app usa l’inglese.

Per scegliere manualmente, seleziona la bandiera o il nome di italiano, inglese, francese, tedesco, spagnolo, polacco, svedese o norvegese bokmål. La finestra e il menu della tray cambiano subito. La scelta viene salvata insieme al tema in `$XDG_CONFIG_HOME/xmg-control-center/interface.json`, di norma sotto `~/.config`. Per annullare la scelta manuale seleziona **Lingua del sistema**. Il programma non cambia la lingua di KDE. I nomi dei profili hardware rimangono Balanced, Enthusiast e Overboost.

## Profili personali e cambio automatico

In **Prestazioni** scegli Balanced, Enthusiast o Overboost. La **Panoramica** mostra il profilo attivo e il motivo dell’ultimo cambio confermato. Nella tray trovi le spunte per XMG e Linux, il cambio in base al carico, i profili personali e il comando per accendere o spegnere la retroilluminazione.

### Adatta il profilo XMG al carico

Attiva l’interruttore sotto i tre profili. Su una nuova installazione parte disattivato. In un aggiornamento conserva la scelta precedente. Il controllo funziona anche con la finestra chiusa nella tray. Usa solo il lavoro misurato e non esamina l’elenco dei programmi.

Con **Gestisci** puoi regolare le soglie e i tempi, annullare una modifica o richiamare i valori iniziali. **Salva** conferma le soglie senza cambiare l’interruttore. L’intervallo di osservazione è di circa due secondi, a cui si aggiungono i tempi di lettura. Il primo campione stabilisce il riferimento. Le durate nella tabella indicano tempo di carico valido, esclusa la latenza del comando.

| Cambiamento | Valori iniziali | Durata |
| --- | --- | --- |
| Da Balanced a Enthusiast | CPU almeno al 20%, un thread molto impegnato oppure carico grafico sostenuto | 6 s |
| Da Balanced a Overboost | CPU almeno al 65% o ramo CPU veloce | 12 s |
| Da Enthusiast a Overboost | Stesse soglie CPU del passaggio diretto | 8 s |
| Da Overboost a Enthusiast | CPU sotto il 35% e attività ancora presente | 40 s |
| Da Overboost o Enthusiast a Balanced | CPU sotto il 12%, senza domanda GPU sostenuta o thread saturo | 60 s |

Le durate partono dopo il primo riferimento valido e hanno la precisione dell’intervallo di osservazione. Il carico di un singolo intervallo CPU non vale come prova dell’intero intervallo GPU appena trascorso. Prima di contare il tempo grafico servono due letture coerenti. La salita diretta a Overboost evita una selezione intermedia se il carico CPU parte subito o dopo un primo breve intervallo medio. È tollerato un calo nella finestra di salita, fino a un massimo di 2,5 s. Servono almeno tre quarti del tempo richiesto ad alto carico e una lettura finale valida ad alto carico.

* Il ramo CPU veloce richiede insieme utilizzo CPU almeno al 52%, frequenza del processore logico più impegnato almeno all’80% del suo limite e potenza CPU almeno a 35 W. Con soglie personalizzate il minimo di utilizzo è il maggiore fra l’80% della soglia alta arrotondato per eccesso e la soglia d’uscita da Overboost più cinque punti. Anche senza misure della frequenza o dei watt resta disponibile la salita con CPU almeno alla soglia alta.
* Anche un thread almeno all’85% con frequenza elevata e almeno 20 W CPU può richiedere Enthusiast.
* La GPU può chiedere e mantenere Enthusiast anche con utilizzo CPU basso. Servono almeno il 65% di utilizzo e metà della potenza limite effettiva nella stessa lettura. Dal 90% della potenza limite bastano 15 punti percentuali di utilizzo in meno. Il tempo si azzera se manca una lettura o si superano 4,5 s tra campioni grafici. Dopo quattro secondi il segnale può mantenere il profilo. La salita richiede la durata impostata per Enthusiast. Un nuovo carico grafico al termine dell’inattività può rinviare la discesa in attesa di conferma. La GPU non partecipa alla richiesta di Overboost.
* Temperature, eventi termici e durata della limitazione restano disponibili per la diagnosi. Il cambio automatico usa il carico, la frequenza e la potenza. Le letture termiche, anche quando mancano, non modificano le decisioni o i tempi di attesa. Se manca la misura di utilizzo della CPU il controllo riparte da un nuovo intervallo valido. Restano indipendenti le protezioni del notebook e i controlli di sicurezza delle prove temporanee sulle ventole.

Il cambio richiede alimentatore, controller scrivibile, accesso locale, limiti coerenti e ventole automatiche. Sono esclusi la fase di avvio di 90 secondi, il ripristino energetico all’accesso e il funzionamento a batteria. Alla ripresa serve una nuova misura. Dopo un tentativo fallito il controllo attende almeno 60 secondi prima di accumulare una nuova salita.

Una scelta manuale XMG o Linux e una variazione esterna osservata del profilo XMG hanno la precedenza. Dalla 0.3.0 il driver verifica anche il profilo di partenza subito prima di inviare il comando. Il tasto del notebook può intervenire fra l’ultima lettura e l’invio. Il controller non offre un’operazione atomica per queste due fasi. Spegnendo l’interruttore o scegliendo **Esci**, l’app tenta di ripristinare il profilo XMG iniziale solo se controlla ancora la modalità corrente e tutti i requisiti sono soddisfatti. Dopo una perdita di continuità non forza il recupero del vecchio profilo. La **X** lascia in esecuzione l’automatismo quando è disponibile la tray. Un errore di salvataggio e un ripristino non confermato sono indicati separatamente.

### Profili personali

In **Prestazioni > Profili personali** puoi creare, duplicare, modificare e cancellare fino a 24 profili con nomi univoci di massimo 40 caratteri. Scegli il profilo XMG, quello Linux, il limite Turbo Boost, la luminosità dello schermo, il livello della tastiera e lo stato della barra LED. Con **Ignora** lasci invariata una regolazione. Salva il profilo e premi **Applica**. Solo una selezione XMG o Linux prende il controllo del profilo energetico. Il valore Linux esplicito prevale sulla sincronizzazione derivata da XMG.

Prima dell’applicazione vengono verificati i requisiti. Se un passaggio fallisce, l’operazione si ferma e i comandi già riusciti restano attivi. Il messaggio indica il passaggio che ha dato errore, le regolazioni confermate, quelle già impostate e quelle rimaste da eseguire. Una regolazione dello schermo più recente prevale su un profilo ancora in corso. L’applicazione di un profilo personale lascia invariate le impostazioni di accesso. Ogni profilo ha un identificatore stabile. Se l’elenco cambia mentre stai scrivendo, l’editor mantiene la bozza e richiede di verificare la selezione.

Le impostazioni risiedono in `gaming.json` e `profiles.json` nella cartella di configurazione XMG. La conversione avviene solo alla prima modifica esplicita. Per la compatibilità con versioni precedenti consulta [Installazione](INSTALL.md). Il vecchio argomento `--page gaming` apre Prestazioni.

In **Sistema > Hardware** il pulsante **Riavvia nel BIOS** appare quando login1 espone la funzione. Richiede conferma esplicita, verifica nuovamente la disponibilità e rispetta i blocchi di riavvio di sistema. Salva prima il lavoro.

## Monitoraggio e profili

La **Panoramica** aggiorna ogni due secondi le temperature CPU e GPU e i relativi grafici. La media mobile copre fino a cinque secondi di dati validi. Un sensore di riserva può offrire soltanto la lettura istantanea. Il campionamento termico della CPU ogni 150 ms circa resta indipendente dal ridisegno. In **Prestazioni** e **Sistema** trovi anche valori istantanei, picchi, numero di eventi termici e durata misurata della limitazione rispetto alla finestra osservata.

La potenza del pacchetto CPU è ricavata dalla variazione del contatore energetico. Dopo una pausa o un azzeramento serve una nuova coppia di letture valide. La GPU NVIDIA usa NVML quando la scheda è già attiva. In mancanza della libreria, con stato di alimentazione incerto o scheda sospesa, i dati mancanti vengono omessi. Una segnalazione del limite di potenza da sola non indica un carico elevato. In **Sistema** il supporto di Dynamic Boost è distinto dall’eventuale errore di inizializzazione documentato dal servizio corrente.

Con il modulo 0.3.1, **Sistema > Diagnostica EC** e `xmg-control-center --diagnose` mostrano le operazioni WMI dal caricamento del modulo, gli errori, la durata media e massima delle transazioni, il tempo di attesa del controller e i tentativi di recupero automatico delle ventole. Le statistiche sono in memoria. Leggerle non genera traffico WMI aggiuntivo.

Con la finestra aperta, il Control Center attende due secondi fra una lettura dei dati del controller e la successiva. Dalla 0.3.0 il driver restituisce in una sola riga profilo, giri, stato della prova e ultimo esito. Quando cambiano le condizioni durante la lettura, la finestra scarta il campione. Con i moduli precedenti l’app confronta lo stato prima e dopo le letture separate. Le temperature della Panoramica continuano a usare i sensori di sistema.

I grafici conservano in memoria fino a 60 secondi di letture. Un trattino indica un dato indisponibile. Con la finestra nascosta si fermano i grafici e le letture della finestra. Solo l’automatismo abilitato conserva i sensori necessari. I campioni grezzi comuni sono condivisi fra i lettori. L’avviso KDE e il timer tastiera sono indipendenti.

In **Panoramica** trascina il cursore **Luminosità schermo** o usa i tasti freccia. PowerDevil regola subito il pannello interno tra il 5% e il 100%. Se hai abilitato il ripristino dello schermo all’accesso, l’app memorizza il valore finale dopo averlo riletto. Il rifiuto di un livello intermedio non cancella la posizione finale. Anche i profili si applicano subito e restano attivi alla chiusura della finestra.

| Profilo XMG | PL1 prolungato | PL2 breve | Spia osservata col tasto |
| --- | --- | --- | --- |
| Balanced | 35 W | 60 W | Spenta |
| Enthusiast | 55 W | 80 W | Metà |
| Overboost | 120 W | 120 W | Intera |

Sono limiti CPU su alimentatore. Il consumo effettivo dipende dal carico. Il tasto fisico funziona anche a finestra chiusa. Il cambio dall’app richiede alimentatore, gestione automatica e lettura coerente del controller e dei limiti. Se manca il driver, sul modello verificato può comparire una stima in sola lettura. Il comando locale e la regola polkit permettono all’utente autorizzato di scegliere il profilo senza password. L’app non modifica il BIOS né le tensioni.

## Alimentazione e batteria

**Alimentazione > Profili Linux** cambia il profilo Linux immediatamente. Le opzioni automatiche si possono attivare separatamente.

* **Sincronizza con XMG** si applica al prossimo cambio di profilo hardware, anche con il tasto fisico. Balanced ed Enthusiast richiedono Bilanciato, Overboost richiede Prestazioni.
* **Cambia il profilo Linux con l’alimentazione** permette di scegliere i profili per alimentatore e batteria. Dopo **Salva** il componente KDE attende il prossimo cambio stabile per 2,5 secondi, anche ad app chiusa. All’accesso queste regole valgono solo se è attivo il ripristino del profilo Linux. Una successiva sincronizzazione XMG può sostituire la scelta.

Per le regole automatiche Linux servono il servizio dei profili energetici su D-Bus e l’avviso KDE attivo. Il [componente di sessione](osd/README.md) conserva i formati `supply-profiles` e `sync-profiles`.

**Batteria** mostra carica, capacità, salute dichiarata, stime e misure elettriche nelle [unità di Linux](https://docs.kernel.org/power/power_supply_class.html). Le stime dipendono dal carico e mancano se il flusso è nullo o i dati sono incoerenti. In **Dettagli batteria** si confrontano le capacità dichiarate da Linux e dal controller. Il significato fisico del contatore CYCN non è stato verificato sul singolo notebook. La tabella ACPI della ROM N.1.06 può sostituire la capacità a piena carica con quella nominale quando CYCN è inferiore a 50. L’eventuale soglia esposta dal sistema rimane in sola lettura. Il simbolo ≈ indica la potenza ricavata da tensione e corrente.

## Illuminazione

**Mantieni la tastiera accesa** impedisce lo spegnimento per inattività quando il notebook è collegato alla corrente e le ventole sono in automatico. Se la tastiera è già spenta, premi un tasto e usa **Accendi**. Puoi sempre spegnerla manualmente. L’opzione è disattivata inizialmente, richiede la conferma di KDE e si applica al computer anche con l’app chiusa. La scelta resta valida al riavvio. A batteria torna a valere il timer del firmware. Se il controllo si sospende per un errore, disattivalo e verifica il driver prima di riattivarlo.

L’immagine in **Panoramica** e **Illuminazione** ricostruisce il NEO 15 del 2020 dalle [foto del modello E20](https://www.xmg.gg/en/news-xmg-neo-m20/). Il ritaglio è incluso nell’app e funziona anche senza connessione. In Panoramica le luci seguono lo stato rilevato. In Illuminazione puoi vedere la modifica prima di applicarla. La tastiera e la fila di LED frontali hanno anteprime indipendenti. Colori e animazioni sono indicativi.

* **Tastiera RGB** mostra il livello e l’effetto comunicati dal dispositivo. Con il collegamento HID, **Spegni** imposta il livello zero conservando l’effetto. **Accendi** e **Applica livello** inviano la luminosità scelta. A livello zero viene proposto l’ultimo valore positivo letto nella sessione o quello salvato per l’accesso. In assenza di entrambi il valore iniziale è 25 su 50. Se un altro programma ha spento completamente il controller, seleziona e applica un effetto o un colore. Se il ripristino è abilitato, l’ultimo stile confermato e il livello positivo sono salvati separatamente dallo stato spento. La tastiera conferma modalità e livello, ma non restituisce la tinta uniforme.
* **Ripristina la luce a batteria** è disponibile in **Illuminazione > Tastiera RGB** con la tastiera ITE e il modulo 0.3.0 o 0.3.1. Parte disattivata. Se la attivi, l’app aperta o nella tray riporta al livello precedente la luce azzerata al distacco o al risveglio a batteria. Il timer di inattività a batteria resta quello del firmware. Al ritorno alla rete o alla ripresa su rete il ripristino dipende invece da **Mantieni la tastiera accesa**. L’app conserva in memoria il livello positivo osservato nella sessione e rispetta uno spegnimento confermato dall’app, dalla tray o da un profilo personale. Se il controller è già illuminato mantiene il livello rilevato. In attesa dell’accesso USB dopo lo sblocco l’app riprova la lettura per un massimo di 90 secondi. Una scrittura con esito incerto non viene ripetuta. La scelta a batteria è memorizzata in `keyboard-battery`. I colori e le impostazioni di accesso restano invariati.
* **Barra LED** controlla solo la striscia del telaio. L’interruttore ha effetto immediato, con alimentatore e ventole in automatico. **Accendi e applica** o **Applica effetto** invia la tinta fissa o la sequenza arcobaleno previa autenticazione. Ogni canale accetta da 0 a 36. Per spegnere la barra usa l’interruttore. L’effetto RGB resta sperimentale e viene bloccato nei rami incompatibili del controller.

Con il modulo 0.3.0 o 0.3.1, dopo uno spegnimento confermato della tastiera ITE il programma può sospendere i controlli del timer. La scelta **Mantieni la tastiera accesa** resta salvata. Quando la riaccendi nell’app il controllo riparte. L’avviso è facoltativo e locale. Il driver dimentica lo stato alla ripresa. Le modifiche fatte da altre applicazioni possono sfuggire.

Le regolazioni non applicate rimangono nella finestra. Le vecchie anteprime su disco vengono ignorate. Al login si può ripristinare solo lo stato acceso o spento della barra.

## Ventole

In **Raffreddamento** puoi vedere la modalità attiva, le velocità delle ventole e le temperature. Solo con un modulo 0.2.x che segnala un aumento temporaneo ancora in corso compare **Torna in automatico**. Dalla 0.3.0 il modulo non attiva aumenti forzati. Overboost resta un profilo energetico.

In **Editor ventole** trascina i punti o usa i pulsanti. I cinque valori rappresentano richieste percentuali nei primi gradini positivi del controller. Il firmware governa le due ventole in base a entrambi gli ingressi termici.

| Curva | T1 | T2 | T3 | T4 | T5 |
| --- | --- | --- | --- | --- | --- |
| Silenziosa | 30 | 30 | 36 | 45 | 60 |
| Base | 30 | 30 | 40 | 50 | 60 |
| Intermedia | 30 | 33 | 44 | 55 | 60 |
| Potenziata | 35 | 40 | 50 | 60 | 65 |

Le richieste devono essere non decrescenti, almeno pari a Silenziosa e al massimo al 65%. L’editor parte dalla curva personale salvata, oppure da Potenziata se manca una scelta. **Salva curva** memorizza solo i cinque livelli in `fan-profile.json`. **Annulla modifiche** riprende la curva salvata. Se il file viene modificato da un’altra sessione, l’editor conserva la bozza e richiede di ricaricare la selezione. I valori si confrontano separatamente con i gradini CPU e GPU di fabbrica. Anche Intermedia può richiedere meno della gestione automatica. Il passaggio al gradino zero non garantisce l’arresto fisico delle ventole. Puoi usare la tastiera per regolare i punti ed esplorare il grafico.

**Verifica EC** controlla i requisiti in sola lettura. **Applica per 30 s** avvia una regolazione sperimentale temporanea, previa conferma e autenticazione. Il driver ricontrolla famiglia, variante, sensori, alimentatore, profilo Balanced, limiti coerenti di 35/60 W e gestione automatica. Richiede CPU sotto 75 °C e GPU sotto 68 °C. Durante l’intervallo il cambio profilo dal tasto è sospeso. La barra di stato indica tempo residuo e livelli e permette di chiedere il ripristino anticipato.

Dalla versione 0.2.1 del modulo l’editor indica il motivo dell’ultimo arresto e i tentativi di ripristino. Il timer del driver è indipendente dalla finestra. Il driver tenta il ripristino anche su perdita di alimentazione, variazione delle condizioni, sospensione e uscita del modulo. I tempi dipendono dalle risposte del controller. Evita altri interventi durante la regolazione. Se il ripristino rimane in attesa, evita carichi intensivi, verifica `xmg-control-center --diagnose` e riavvia se necessario. La selezione salvata si apre nell’editor. L’applicazione al controller richiede sempre una conferma manuale. Un’interruzione duratura delle comunicazioni può lasciare la regolazione attiva oltre il termine nominale.

## Letture del controller

**Raffreddamento > Curve di fabbrica** confronta tre famiglie e tre profili dell’EC 1.18. La selezione modifica solo i grafici. La linea azzurra mostra i passaggi in salita e quella arancione i passaggi in discesa. I valori sono sulla scala interna da 0 a 200. La fascia azzurra indica dove due gradini CPU possono dare la stessa richiesta. Con la GPU al gradino zero può cambiare il comportamento della seconda ventola. Le soglie non garantiscono un numero di giri. Il punto del campione compare solo per la tabella rilevata e con una temperatura valida.

**Sistema > Diagnostica EC** legge un campione all’apertura. **Rileggi EC** richiede un altro campione. Le letture sono sequenziali e possono riferirsi a istanti diversi. I contatori sono passi interni. I sensori generali possono differire da quelli del controller.

Il firmware filtra le temperature. Nel ramo GPU può inoltre riutilizzare il valore precedente o impostare 32 dopo dieci risposte non valide. In caso di dubbi la pagina sospende l’indicazione in °C per la GPU e segnala il numero grezzo, il contatore 069D e il bit GC6I. Una lettura di 32 da sola non attiva l’avviso. Le colonne `gpu_misses` e `gpu_skip` della traccia riportano queste informazioni. Un valore zero in entrambe non garantisce che l’ultimo dato sia recente. Le richieste del controller rimangono visibili anche in caso di temperatura incerta.

Nella stessa pagina **Possibile vincolo EC** indica che il codice aggregato e i due limiti secondari coincidono con una voce della tabella del firmware. È uno degli ingressi del calcolo dei limiti CPU. I due valori PL1 e PL2 pubblicati dall’EC restano distinti. Un vincolo secondario inattivo non esclude altri vincoli. I codici CPU e GPU sono dati di stato, non temperature, percentuali o velocità. In presenza di letture discordanti vengono mostrati i due valori grezzi. Si tratta di letture diagnostiche, senza modifiche alla regolazione.

### Traccia facoltativa

`xmg-control-center --diagnose` include il campione termico e, quando disponibile, il confronto batteria. Per raccogliere 12 campioni senza inviare comandi si può usare il terminale.

```sh
xmg-control-center --trace-ec 12 > letture-e20.csv
```

Sono ammessi da 1 a 60 tentativi, con una pausa di tre secondi tra la fine di uno e l’inizio del successivo. Il CSV separato da punto e virgola usa nomi stabili. I tempi start_ms ed end_ms sono relativi al comando. uptime_ms parte dal boot. I due limiti CPU in microwatt rimangono vuoti se non sono leggibili o cambiano durante la raccolta. I limiti EC sono valori grezzi, normalmente confrontabili con watt nello stato stabile. I campi col suffisso _hex sono esadecimali. cpu_code_hex e gpu_code_hex riguardano il secondo percorso termico. limit_code_hex è il codice aggregato di più sorgenti e cap1 e cap2 sono i valori candidati. Uno zero su queste ultime due colonne corrisponde a nessun limite da questa sorgente nel ramo studiato. L’uscita standard contiene solo intestazione e righe riuscite. Gli errori vanno sul canale diagnostico e rendono non nullo il codice d’uscita. Il programma non crea file di log automaticamente.

Le tracce e la diagnostica sono in sola lettura. Il driver sospende i campioni estesi durante un aumento temporaneo o una prova della curva. Le verifiche offline richiedono una conferma successiva sul notebook.

## Turbo Boost e avvio

Apri **Prestazioni > Turbo Boost** oppure **Impostazioni > Avvio e accesso**. Il comando diretto è `xmg-control-center --page turbo`. Le nuove opzioni di ripristino sono disattivate all’installazione.

* **Applica limite** cambia subito il tetto di frequenza delle 16 CPU logiche dell’i7-10875H con Intel P-State attivo. I limiti disponibili sono 4,0, 4,2, 4,5, 4,7, 4,9 e 5,1 GHz. L’ultimo ripristina il massimo originale. Il Turbo rimane abilitato. Il valore indica un massimo, la frequenza effettiva dipende dal carico e dai vincoli del processore. Il programma attende fino a un secondo e conferma il limite con due letture di tutte le CPU logiche. In caso di errore tenta di annullare anche le richieste ancora in attesa e ricontrolla i valori precedenti.
* **Configura avvio** apre le impostazioni di sistema e della sessione. Per memorizzare il tetto attivo abilita il ripristino a KDE, seleziona **Limite Turbo Boost** e salva. Quando questa opzione è attiva, anche i successivi cambi confermati con **Applica limite** aggiornano il limite salvato.
* **Prima del login** vale per l’intero notebook. Scegli un profilo XMG, un limite CPU o entrambi, poi premi **Salva avvio** e conferma come amministratore. La scelta vale dal prossimo avvio. Il limite CPU vale anche a batteria. Il profilo hardware si applica solo con alimentatore. Per rimuovere questa configurazione seleziona **Ignora** in entrambe le righe e premi **Disattiva avvio**. Il valore attivo resta invariato.

Il servizio `xmg-e20-boot.service` parte prima della schermata di accesso, senza aprire finestre. Legge solo le scelte di sistema in `/etc/xmg-e20-boot.conf`. Applica prima il limite CPU e attende fino a 90 secondi che il controller risponda con profilo e limiti di potenza coerenti. La schermata di accesso rimane disponibile durante l’attesa. Se accedi subito, il profilo potrebbe essere applicato dopo l’ingresso in KDE. Il servizio conserva un profilo già diverso da Balanced all’inizializzazione e rispetta un limite CPU diverso da quello originale o richiesto. Per controllare l’esito usa `journalctl -b -u xmg-e20-boot.service`. Il servizio termina dopo il tentativo.

Per ogni voce gestita all’avvio il ripristino personale sospende la corrispondente scelta KDE, che torna valida quando scegli **Ignora**. Schermo, luci e profilo energetico Linux restano nella sessione. Se hai attivato la sincronizzazione, un cambio del profilo XMG rilevato durante la sessione può ancora cambiare il profilo Linux.

## Ripristino all’accesso

In **Impostazioni > Avvio e accesso** attiva **Ripristina impostazioni** e premi **Salva accesso**. Si possono scegliere separatamente tastiera RGB, barra LED, schermo interno, profilo XMG, profilo Linux e limite Turbo Boost. Sotto le voci selezionate trovi i valori salvati. L’etichetta **Sistema** indica una scelta gestita prima del login. Il salvataggio iniziale usa lo stato corrente e i successivi comandi confermati dall’app aggiornano le rispettive voci. Le anteprime e le ventole forzate sono escluse. Le modifiche esterne, incluse le pressioni del tasto fisico, si possono acquisire scegliendo nuovamente **Salva accesso**.

La tastiera può comunicare l’effetto ma non la tinta RGB uniforme. Se il colore era già impostato prima di abilitare il ripristino, selezionarlo e premere **Applica colore** per memorizzarlo. Il ripristino a batteria salta barra e profilo hardware. La preferenza di sincronizzazione si applica ai successivi cambi del profilo XMG.

KDE esegue una volta il comando senza finestra tramite `/etc/xdg/autostart/xmg-control-center-restore.desktop`. Senza una preferenza attiva non viene inviato alcun comando. Il file `~/.config/xmg-control-center/login.json` contiene le scelte. `--check-restore` mostra il piano senza modifiche, `--save-session` attiva il ripristino dei valori correnti mantenendo la preferenza Turbo Boost e `--restore-session` applica le scelte salvate. Non viene scritta una configurazione permanente nel firmware.

All’accesso il programma verifica subito tastiera e schermo. Riprova solo le voci ancora in attesa, per un massimo di 90 secondi dall’avvio del ripristino. Se deve ripristinare sia il profilo XMG sia quello Linux, aspetta che il controller e i limiti CPU concordino prima di procedere. Una modifica alle preferenze salvate interrompe il ripristino in corso. Se rileva un altro profilo Linux durante l’attesa o un profilo hardware diverso da Balanced all’uscita dall’inizializzazione, lascia invariate le scelte dei profili.

Nei primi 90 secondi dal boot, il messaggio **Inizializzazione del controller in corso** indica che il driver E20 ha restituito un errore di protocollo con alimentatore collegato e limiti CPU di 45/135 W. Questi limiti non identificano un profilo. I comandi XMG restano sospesi finché il controller non restituisce uno stato valido. Un errore persistente torna visibile come indisponibilità. L’attesa non imposta valori di potenza o velocità delle ventole.

## Avviso del tasto fisico

Con KDE Plasma su Wayland la selezione del tasto dei profili mostra per due secondi il nome in alto a sinistra, anche a finestra chiusa. I clic nell’applicazione e i cambi del profilo energetico Linux non richiedono l’avviso. L’anteprima con `/usr/bin/xmg-profile-osd --preview Balanced` non cambia la modalità del notebook. Per disattivare l’avvio all’accesso si usa **Impostazioni di sistema > Avvio automatico > Avviso profilo XMG**. Vedi [funzionamento, prove e limiti](osd/README.md).

## Compilazione e verifiche

Eseguire `./install.sh --build` per compilare e verificare il progetto senza installare nulla. Con `--screenshot /percorso/immagine.png` la finestra si apre in sola lettura, salva l’immagine richiesta ed esce. Anche in questa modalità i dati sono quelli del computer.

La finestra Tauri incorpora gli asset di `ui/`. I comandi Rust in `src/app/commands.rs` verificano le richieste e riusano i gestori dell’hardware. Le letture sono in `src/app/telemetry.rs`. I test del browser risiedono in `tests/` e rimangono esclusi dall’eseguibile. Per le verifiche di interazione opzionali eseguire `node tests/browser.cjs` e `node tests/browser-failures.cjs` con Playwright disponibile e la variabile `CHROMIUM` impostata sul percorso del browser se necessario.

## Tastiera del modello E20

La regola di sistema separata /usr/lib/udev/rules.d/70-xmg-control-center-rgb.rules riguarda la sola interfaccia USB 01 del dispositivo 048d:6004, revisione 0003, protocollo 00. Il gestore della sessione attribuisce l’accesso al dispositivo alle applicazioni dell’utente locale attivo. Il programma usa Python 3 in modalità isolata per comunicare con hidraw e controlla anche l’impronta del descrittore HID. Interrompe l’operazione se il controller non è univoco o la risposta è inattesa. Mantiene il blocco esclusivo condiviso con XMG Backlight. Per i colori il controller conferma modalità e livello, la tinta effettiva richiede un controllo visivo.

Riferimenti tecnici. Vedi la [documentazione del kernel Linux su hidraw](https://docs.kernel.org/hid/hidraw.html), descrittore della tastiera del notebook e protocollo del driver ite8291r3-ctl disponibile sul portatile.
