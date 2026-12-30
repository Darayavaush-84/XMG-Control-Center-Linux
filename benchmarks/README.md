# Misure locali del NEO 15 E20

Gli strumenti di questa cartella sono separati dall’app. Le prove automatiche eseguono soltanto i controlli in memoria. L’eseguibile di rendering va compilato e avviato esplicitamente.

## Confrontare i profili

Sono necessari G++, OpenMP, EGL, OpenGL ES 3, nvidia-smi, powerprofilesctl, Python 3 e l’accesso in lettura ai contatori del pacchetto Intel e al driver XMG. Il controllo si aspetta la RTX 2070 del notebook su 0000:01:00.0. Il rendering avviene fuori schermo a 1920 × 1080 con quattro campioni dello shader per pixel e una sincronizzazione a ogni fotogramma. La scena mista aggiunge una simulazione numerica a sei thread prima di ogni fotogramma. Per i risultati del 29 dicembre si sono usati i 16 processori logici del notebook, senza cambiare il limite Turbo di 4.500 MHz.

Dalla cartella `linux` si può compilare il programma e misurare un profilo già selezionato. I nomi delle directory di destinazione devono essere nuovi.

```bash
g++ -std=c++17 -O3 -Wall -Wextra -Werror -fopenmp benchmarks/render.cpp -lEGL -lGLESv2 -o /tmp/xmg-e20-render
python3 -B benchmarks/measure.py gpu /tmp/xmg-fps/1-balanced-gpu --render /tmp/xmg-e20-render --long
python3 -B benchmarks/measure.py mixed /tmp/xmg-fps/1-balanced-mixed --render /tmp/xmg-e20-render --long
```

Per confrontare le prestazioni tieni fissi il profilo Linux, il limite Turbo, le ventole automatiche e l’alimentazione da rete. Disattiva temporaneamente il cambio di profilo e la sincronizzazione con Linux se sono attivi, annotando le scelte da ripristinare. Gli script di questa cartella leggono il profilo e si fermano se cambia. Nessuno script qui imposta il profilo del notebook. Le soglie d’interruzione del carico valgono solo per la misura.

Ripeti per i tre profili con lo stesso numero di passaggi, alternando l’ordine, e lascia raffreddare il notebook tra i passaggi. Mantieni in directory separate le serie lunghe e brevi. Calcola le mediane con `python3 -B benchmarks/summarize.py /tmp/xmg-fps`. Ogni sottocartella deve corrispondere a una misura completa.

- Ogni misura esclude 240 fotogrammi di avviamento. La prova breve misura 1.500 fotogrammi grafici o 720 misti. Quella lunga ne misura 4.800 o 1.800.
- Gli FPS sono il numero di fotogrammi diviso per il tempo complessivo. Il valore 1% low è 1.000 diviso per la media, in millisecondi, dell’1% dei fotogrammi più lenti, arrotondando il numero di fotogrammi per eccesso. Il percentile 99 è un tempo in millisecondi.
- I campioni di potenza e frequenza sono raccolti ogni mezzo secondo circa. La potenza CPU deriva dalla differenza del contatore RAPL, la potenza GPU è la mediana delle letture. I millisecondi di limitazione sono la variazione del contatore del pacchetto per prova, quindi dipendono anche dalla durata.
- Le misure riguardano queste scene e questo hardware. Una differenza di FPS in un gioco va verificata in quel gioco.

## Valutare soglie e isteresi senza accedere all’hardware

`fan_plan.py` legge le stesse tabelle di riferimento verificate dai test Rust. Crea un esempio con due canali ipotetici, poi modifica il documento. Ogni canale ha una curva CPU e una curva GPU separate.

```bash
python3 -B benchmarks/fan_plan.py --example 5B9F > /tmp/xmg-piano.json
printf '[[48,35],[53,35],[56,35],[53,35],[49,35]]\n' > /tmp/xmg-sequenza.json
python3 -B benchmarks/fan_plan.py --plan /tmp/xmg-piano.json --trace /tmp/xmg-sequenza.json
```

Le soglie `up` sono superate in salita con un confronto stretto, le `down` in discesa quando la temperatura scende sotto la soglia. Ogni coppia di ingressi corrisponde a una chiamata della routine. Le temperature sono intere e si può avanzare di un solo gradino a ogni chiamata. Il gradino zero è implicito. I `levels` sono richieste nella scala dell’editor. Per ciascun canale si prende la maggiore fra la richiesta CPU e quella GPU.

Il confronto esplora da fermo gli stati raggiungibili nel campo ammesso dalla prova temporanea. Mantiene per ogni ingresso la storia minima che ha raggiunto lo stato del firmware e quelli dei due canali ipotetici. Un conflitto restituisce il primo esempio che lo dimostra. Si possono provare, per esempio, un secondo gradino CPU a 45 sul solo secondo canale, oppure una seconda soglia di discesa CPU a 48 su entrambi.

`compatible: true` indica che la richiesta comune può essere descritta da cinque valori condivisi. `false` indica un conflitto. `null` segnala che un gradino non è stato raggiunto. Restano sotto il controllo del firmware l’avviamento, la rampa, le differenze tra uscite e lo spegnimento. Lo strumento non scrive configurazioni né invia richieste al controller. Nessun risultato è una misura dei giri, del rumore o del rendimento termico.
