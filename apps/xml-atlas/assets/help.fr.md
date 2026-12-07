# Aide de XML Atlas

XML Atlas ouvre rapidement les grands fichiers XML et les présente sous trois formes : un arbre, une grille et le texte source.
Les trois vues montrent le même document : toute modification dans l’une se répercute sur les autres.

## Ouvrir des fichiers

- Fichier > Nouveau (Ctrl+N) crée un document sans titre. Son nom vous sera demandé au premier enregistrement.
- Choisissez Fichier > Ouvrir… (Ctrl+O), déposez des fichiers sur la fenêtre ou indiquez leur nom en ligne de commande. Sur macOS, vous pouvez aussi double-cliquer sur les fichiers dans le Finder ou les déposer sur l’icône du Dock.
- Chaque fichier s’ouvre dans son propre onglet. Ctrl+Tab et Ctrl+Maj+Tab passent d’un onglet à l’autre ; Ctrl+W ferme l’onglet actif. Fichier > Fichiers récents liste les derniers fichiers ouverts.
- Les fichiers dont l’encodage n’est pas UTF-8 (Latin-1, UTF-16, etc.) s’ouvrent tels quels et sont enregistrés dans leur encodage d’origine.
- Même un fichier XML mal formé peut être ouvert. La liste des problèmes, sous le texte source, indique chaque erreur ; cliquez dessus pour atteindre son emplacement.
- Si un autre programme modifie le fichier ouvert, un avis au-dessus des vues propose de le recharger.
- Un fichier minifié, dont les éléments occupent une seule longue ligne, s’ouvre avec le retour à la ligne automatique. Un avis propose de le mettre en forme, ou de l’afficher mis en forme sans le modifier.

## Les fichiers JSON et TOML

- Un fichier en `.json`, `.geojson`, `.jsonld` ou `.webmanifest` s’ouvre comme JSON ; un
  fichier en `.toml`, ainsi que `Cargo.lock`, comme TOML. Fichier > Nouveau JSON et Nouveau
  TOML créent un document vide.
- Le JSON est strict : un commentaire ou une virgule finale est une erreur. Un fichier
  comportant des erreurs s’ouvre quand même.
- L’arbre d’un fichier TOML suit sa disposition : chaque `[table]` et `[[table]]` est une
  ligne.
- La sélection d’un tableau d’objets, ou d’une `[[table]]`, affiche une grille avec une
  colonne par clé.
- Dans l’arbre, Entrée ou un double-clic modifie une valeur et F2 renomme une clé ; Suppr,
  Ctrl+D et Alt+Maj+Haut et Bas suppriment, dupliquent et déplacent. Édition > Valeur propose
  les mêmes commandes. Dans la grille, F2 ou un double-clic modifie une cellule.
- Une chaîne reste une chaîne. Une autre valeur accepte toute valeur saisie, comme `null`,
  `5` ou `"text"` entre guillemets. Les nouveaux membres et éléments s’ajoutent dans le
  texte source.
- La suppression d’une table TOML emporte ses clés, les tables qu’elle contient et le
  commentaire placé juste au-dessus. Parmi les tables, seules les `[[tables]]` peuvent être
  dupliquées et déplacées.
- Mettre en forme et Compacter fonctionnent pour JSON, pas pour TOML. XPath, le diagramme,
  les références, les schémas, la reprise de différences et la fusion sont réservés au XML.
- La comparaison de deux fichiers JSON ou TOML porte sur leurs données : la mise en page et
  l’ordre des clés ne sont pas des différences, un commentaire TOML non plus.

## Les menus

- Fichier : créer, ouvrir, enregistrer ou fermer un document, accéder aux paramètres et quitter.
- Édition : annuler et rétablir, utiliser le presse-papiers, rechercher et remplacer. Le sous-menu Élément permet de renommer, supprimer, dupliquer et déplacer un élément vers le haut ou vers le bas.
- Affichage : choisir la disposition, les volets visibles, les options de l’arbre, le retour à la ligne, la vue divisée, la barre d’outils, la police et le thème.
- Navigation : remonter au parent ou ouvrir la sélection, aller à la cible d’une référence ou à une ligne, changer d’onglet et gérer les signets.
- Outils : XPath, Comparer avec…, Comparer avec une révision…, Mettre en forme, Compacter et Références.
- Une commande indisponible est grisée ; survolez-la pour savoir pourquoi.

## La barre d’outils

Sous les menus se trouvent les boutons Nouveau, Ouvrir, Enregistrer, Couper, Copier, Coller, Annuler, Rétablir, Rechercher, XPath, Remonter au parent, Ouvrir la sélection, Mettre en forme et Diagramme. Survolez un bouton pour lire son nom. Affichage > Barre d’outils permet de masquer la barre.

## L’arbre

- L’arbre montre les éléments ; les attributs et le texte occupent des lignes distinctes. Décochez Affichage > Attributs dans l’arbre pour masquer les lignes d’attributs.
- Cliquez sur un élément pour le sélectionner : la grille affiche ses enfants et le texte source le met en évidence.
- Les flèches permettent de se déplacer et de déplier les branches. Début, Fin, Page préc. et Page suiv. permettent de se déplacer plus vite. Alt+Haut remonte au parent ; Alt+Bas ouvre la sélection.
- Un clic droit sur un élément propose Renommer (F2), Supprimer (Suppr), Dupliquer (Ctrl+D), Déplacer vers le haut (Alt+Maj+Haut) et Déplacer vers le bas (Alt+Maj+Bas). Les mêmes commandes figurent dans Édition > Élément.

## La grille

- Chaque ligne représente un enfant de l’élément sélectionné. Les colonnes correspondent aux attributs (`@name`) et aux éléments enfants de cette ligne. Une cellule qui représente des éléments enfants indique leur nom et leur nombre.
- Une cellule vide indique une valeur vide ; une cellule hachurée indique que l’attribut ou l’élément enfant est absent.
- Cliquez sur un en-tête pour trier la colonne, puis à nouveau pour inverser le tri. Cliquez sur `#` pour rétablir l’ordre du document. Un clic droit sur un en-tête permet de masquer des colonnes.
- Double-cliquez sur une ligne ou appuyez sur Entrée pour l’ouvrir. Retour arrière remonte au parent.
- Cliquez sur une cellule et appuyez sur F2 pour modifier sa valeur. Au-delà de 100 000 caractères, modifiez-la dans le texte source. Le volet de cellule à côté de la grille affiche la valeur sélectionnée en entier jusqu’à 100 000 caractères ; *Copier la valeur entière* permet de copier aussi les valeurs plus longues. Le menu Affichage permet de masquer le volet.

## Le diagramme

- Affichage > Diagramme (Ctrl+Maj+D) affiche la structure du document à la place de la grille. Chaque case représente un chemin de noms d’éléments, par exemple `orders/order/items/item`. Elle indique le nombre d’éléments correspondants, les noms de leurs attributs et la mention `texte` s’ils contiennent du texte. La structure est lue au premier affichage, puis relue peu après chaque modification.
- Cliquez sur une case pour sélectionner le premier élément de ce chemin. Cliquez à nouveau ou appuyez sur F3 pour passer au suivant. La case de l’élément sélectionné dans l’arbre, la grille ou le texte source est mise en évidence.
- Le petit cercle à droite d’une case permet de replier ou de déplier ses enfants. Chaque onglet garde en mémoire les branches repliées.
- Faites glisser le diagramme ou utilisez la molette pour vous déplacer. Ctrl+molette change le zoom ; Ctrl+0 le ramène à 100 %.
- Lorsqu’un élément est imbriqué dans un élément du même nom (des sections dans des sections, par exemple), chaque profondeur a son chemin. Le diagramme affiche les 2 000 premiers chemins et signale s’il en existe d’autres.

## Le texte source

- Le texte source s’affiche avec une coloration syntaxique. Saisissez du texte comme dans tout éditeur : l’arbre et la grille se mettent à jour.
- Un clic sur une ligne sélectionne son élément dans l’arbre.
- Alt+Z active ou désactive le retour à la ligne automatique. Dans les deux cas, vous pouvez lire les très longues lignes jusqu’au bout.
- Affichage > Vue mise en forme montre le document indenté, tel que Mettre en forme l’écrirait, sans modifier un seul octet du fichier. Vous ne pouvez pas y écrire : Afficher le texte du fichier, dans l’avis au-dessus, revient au texte. Les numéros à côté comptent ses lignes ; la barre d’état donne toujours la ligne et la colonne dans le fichier. Copier copie les lignes telles qu’elles sont affichées.
- Affichage > Police… permet de choisir la police, le style et la taille pour le texte source, l’arbre et la grille. Seules les polices à chasse fixe sont proposées.
- Affichage > Diviser, ou Diviser dans le menu contextuel du texte, montre le document dans une autre vue au-dessus, en dessous, à gauche ou à droite de la dernière utilisée : jusqu’à 4 vues, chacune avec son propre défilement. L’arbre, la grille, Rechercher et Aller à la ligne agissent sur la vue où vous avez cliqué ou saisi en dernier, dont l’en-tête est mis en évidence. Le bouton de division en haut à droite du texte fait de même : un clic divise vers la droite, Alt+clic vers le bas. Chaque vue a alors un en-tête avec le nom du fichier. Faites glisser les bordures entre les vues ; la croix après le nom ferme une vue.

## Les références

- Certains fichiers utilisent leurs propres références, décrites dans des fichiers de règles. Leur résolution est désactivée tant que vous n’avez pas coché Outils > Références > Résoudre les références.
- Fichier > Paramètres > Références liste les fichiers de règles. Importez ou créez un fichier, activez-le et indiquez dans « Utiliser pour » les documents visés : `catalog*.xml` pour un nom, `*/XML/*catalog.xml` pour un chemin, `*` pour tous les documents. Si plusieurs fichiers de règles correspondent, le premier dans la liste l’emporte.
- Un fichier de règles placé à côté d’un fichier XML n’est pas utilisé automatiquement : importez-le.
- « Modifier… » dans la liste ou « Modifier les règles… » dans l’aperçu ouvre un fichier de règles. Sous le texte figurent les erreurs avec leur ligne et le nombre de correspondances de chaque règle dans le document affiché. « Insérer » ajoute un modèle à la position du curseur. Dans le texte des règles, Ctrl+S enregistre les règles et non le document. L’en-tête de l’aperçu affiche le résultat de la vérification ; cliquez dessus pour modifier les règles.
- Exemple : `{"includes": [{"element": "Include", "attribute": "src"}], "contexts":
  {"Shared": {"path": "/Doc/Shared"}}}` fait de `<Include src="Shared:Parts"/>` une référence à l’élément `Parts` situé dans `/Doc/Shared`. La clé `includes` désigne les éléments qui servent de références et l’attribut qui en indique la cible ; `contexts` associe un emplacement au nom placé avant les deux-points.
- F12 mène alors à la cible de la référence sélectionnée. Les références sans cible figurent dans la liste des problèmes.
- Outils > Références > Aperçu avec références résolues affiche l’élément sélectionné après résolution. « Arbre de l’aperçu » le présente sous forme d’arbre. Le fichier n’est jamais modifié.

## Rechercher et remplacer

- Ctrl+F ouvre la recherche et Ctrl+H le remplacement. Entrée ou F3 va à l’occurrence suivante ; Maj+Entrée ou Maj+F3 revient à la précédente. La barre de recherche propose les options « Respecter la casse » et « Mot entier ».
- « Remplacer » insère le texte de remplacement tel quel, y compris dans les balises et les noms. Si le document n’est plus bien formé, la barre d’état le signale et la liste des problèmes indique où se trouve l’erreur. Ctrl+Z annule le remplacement. « Tout remplacer » s’annule en une seule fois.

## XPath

- Outils > XPath… (Ctrl+Maj+X) ouvre une barre où saisir une expression XPath 1.0, par exemple `//order[@status='open']`, `count(//item)` ou `//order[@id='42']/customer/name`. Entrée exécute la requête ; le bouton de liste donne accès aux expressions déjà exécutées. Dans le champ vide, Tab insère l’exemple affiché. Pendant la saisie, la barre indique si l’expression est valide. Une expression incorrecte est encadrée de rouge ; l’emplacement de l’erreur est souligné et un message indique ce qui est attendu.
- Les nœuds sélectionnés apparaissent en bas, avec leur ligne, leur chemin et leur valeur. Cliquez sur un nœud pour l’atteindre. Tant que la barre est ouverte, F3 et Maj+F3 parcourent les résultats. Si le résultat est un nombre, du texte ou un booléen (vrai/faux), il s’affiche dans la barre.
- Un indicateur tourne pendant les requêtes longues. « Arrêter » interrompt la requête. Après une modification, Entrée permet de la relancer.
- Les noms sans préfixe correspondent aussi aux éléments de l’espace de noms par défaut de la racine. Un texte composé uniquement de caractères d’espacement entre deux éléments ne constitue pas un nœud.

## Schémas

- Un document qui nomme son schéma XML dans `xsi:schemaLocation` ou
  `xsi:noNamespaceSchemaLocation` est vérifié automatiquement : à l’ouverture et après
  chaque pause dans la saisie. Un emplacement relatif est cherché dans le dossier du document.
- Les erreurs vont dans la liste des problèmes, précédées de *Schéma :*, sur l’élément ou
  l’attribut concerné. La barre d’état indique *Valide*, le nombre d’erreurs de schéma ou
  *Aucun schéma* ; un clic mène à la première erreur ou à Paramètres > Schémas.
- Paramètres > Schémas liste des schémas utilisés à la place de celui que nomme un
  document : Ajouter… un schéma, puis indiquer ses documents dans « Utiliser pour », comme
  pour les fichiers de règles. Le premier activé qui nomme le document est utilisé.
- Rien n’est téléchargé. Un schéma qui importe `https://…` est lu depuis une copie locale :
  associez le début de l’adresse à un dossier dans Adresses web.
- `xml-atlas-cli validate FILE` fait de même en ligne de commande ; `--schema` donne le
  schéma.

## Comparer des fichiers

- Outils > Comparer avec… compare la structure du document à celle d’un autre fichier. La mise en page ne compte pas : un fichier et sa copie mise en forme sont donc identiques. La comparaison ignore les espaces entre balises, l’ordre des attributs, le choix des guillemets, les fins de ligne, l’encodage et la manière de représenter un caractère.
- Outils > Comparer les onglets (Ctrl+Maj+M) compare deux onglets ouverts : choisissez le
  second avec Ctrl+clic, ou utilisez Comparer avec dans le menu contextuel d’un onglet. Pour
  le XML, une différence peut être reprise dans les deux sens.
- Outils > Comparer avec une révision… compare le document à une version antérieure du fichier dans Git. Sélectionnez l’index, le fichier sur le disque ou un commit dans la liste, du plus récent au plus ancien. Le dépôt Git est consulté en lecture seule.
- Les différences sont listées à gauche et marquées dans les deux arbres et les deux textes sources : un plus vert pour ce qui n’existe qu’à droite, un moins rouge pour ce qui n’existe qu’à gauche et un tilde ambré pour ce qui a changé. Cliquez sur une différence, ou utilisez F8 et Maj+F8 pour passer à la suivante ou à la précédente. Les arbres se déplient jusqu’à elle.
- Au-dessus des textes sources, « Ignorer les commentaires » et « Ignorer les instructions de traitement » relancent la comparaison sans tenir compte de ces contenus.
- « Défiler ensemble », activé par défaut, garde les deux côtés au même endroit : faire défiler un texte fait défiler l’autre, et un élément choisi dans un arbre est aussi choisi dans l’autre. Là où une partie n’existe que d’un côté, l’autre côté attend qu’elle soit passée.
- « Reprendre depuis » applique à votre document la version de l’autre côté pour la différence choisie. « Tout reprendre » applique toutes les différences en une fois. Seul votre document change ; l’autre fichier ou révision reste en lecture seule. Chaque opération peut être annulée et la comparaison se met à jour. Un élément présent d’un seul côté est repris en entier.
- Les deux textes sources sont en lecture seule. « Fermer la comparaison » ramène au document. La comparaison appartient à son onglet et se ferme avec lui.
- Outils > Fusionner des fichiers… fusionne deux fichiers dans un nouveau document : votre version et l’autre version, avec une base facultative (leur version antérieure commune). Le résultat s’ouvre dans un nouvel onglet et part de votre version. La fusion ne modifie aucun des fichiers. Choisissez chaque fichier avec son bouton ou saisissez ou collez son chemin ; laissez « Base » vide pour une fusion à deux fichiers.
- Avec une base, les modifications propres à l’autre version sont reprises automatiquement. Il y a conflit lorsque les deux versions modifient différemment la même partie.
- Sans base, on ne peut pas savoir qui a modifié quoi : chaque différence est un conflit. « Partout ma version » et « Partout l’autre version » résolvent tous les conflits encore ouverts en une fois.
- Les fichiers sont côte à côte, le résultat en dessous. Les modifications et les conflits sont listés à gauche. Les flèches passent d’un conflit ouvert à l’autre ; F8 et Maj+F8 parcourent toute la liste. Pour résoudre un conflit, choisissez « Base », « Ma version » ou « Autre version ». Lorsque chaque version a fait un ajout, les choix « Les deux » conservent les deux ajouts.
- Tant qu’il reste un conflit, le résultat ne peut être ni modifié ni enregistré. Vous pouvez ensuite le modifier à la main ; annulez vos modifications pour revenir sur un choix. « Enregistrer le résultat » demande un fichier et propose celui de votre version. Le résultat peut remplacer votre version après confirmation du système, mais jamais la base ni l’autre version.

## Fusionner avec Git

Git peut ouvrir XML Atlas pour résoudre un conflit dans un fichier XML. XML Atlas ne modifie aucun paramètre de Git. Dans un dépôt, exécutez une fois les commandes suivantes (avec `--global` pour les appliquer à tous vos dépôts) :

- `git config merge.tool xml-atlas`
- `git config mergetool.xml-atlas.cmd 'xml-atlas --merge "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED"'`
- `git config mergetool.xml-atlas.trustExitCode true`

Lorsqu’une fusion s’arrête sur un conflit, lancez `git mergetool` en indiquant les fichiers XML concernés, par exemple `git mergetool -- orders.xml`. Sans nom de fichier, Git propose tous les fichiers en conflit, y compris ceux qui ne sont pas au format XML.

- La fusion s’ouvre dans une fenêtre distincte, même si XML Atlas est déjà lancé. Résolvez les conflits, cliquez sur « Enregistrer le résultat » pour écrire directement le fichier attendu par Git, puis fermez la fenêtre.
- Git ne considère le conflit comme résolu que si le résultat a été enregistré à cet emplacement. Fermer la fenêtre sans enregistrer laisse le fichier en conflit.
- Si les deux branches ont ajouté le fichier, il n’y a pas de base : la fusion se fait sans elle. Lors d’un rebasage, « Ma version » désigne la branche sur laquelle vous rebasez vos modifications.
- La commande `xml-atlas` doit être accessible dans le PATH. Sur macOS, indiquez son chemin complet entre guillemets dans la commande, par exemple `/Applications/XML Atlas.app/Contents/MacOS/xml-atlas`. Git conserve une copie du fichier avec le suffixe `.orig`, sauf si `mergetool.keepBackup` vaut `false`.

Git peut aussi fusionner automatiquement les fichiers XML lors d’une fusion de branches sans conflit :

- `git config merge.xml-atlas.driver 'xml-atlas-cli merge3 %O %A %B -o %A'`
- Dans le fichier `.gitattributes` du dépôt, ajoutez la ligne `*.xml merge=xml-atlas`.
- En cas de conflit, le fichier reste tel qu’il est dans votre branche : aucune modification de l’autre branche n’est intégrée, même en l’absence de conflit sur certaines parties. Ne l’ajoutez pas à l’index tel quel : lancez `git mergetool`.

## Mettre en forme

- Outils > Mettre en forme (Ctrl+I) indente le document en ne modifiant que les espaces entre les balises. Le texte, le contenu mixte et les parties marquées `xml:space="preserve"` restent intacts.
- Outils > Compacter place le document sur une seule ligne.
- Outils > Options de mise en forme… permet de régler l’indentation, les tabulations et le nombre d’attributs par ligne, et de choisir si les commentaires et les espaces en début et en fin de texte doivent être supprimés.
- Chacune de ces opérations s’annule en une seule fois.

## Annuler et enregistrer

- Ctrl+Z annule une opération ; Ctrl+Y ou Ctrl+Maj+Z la rétablit, même après une mise en forme.
- Ctrl+S enregistre ; Ctrl+Maj+S enregistre sous un autre nom. L’enregistrement est atomique : en cas d’échec, l’ancien fichier reste intact. Seules vos modifications sont écrites ; la marque d’ordre des octets et les fins de ligne sont conservées.
- Si des modifications ne sont pas enregistrées, une confirmation vous est demandée avant de fermer l’onglet ou la fenêtre.

## Raccourcis clavier

- Ctrl+N : nouveau document ; Ctrl+O : ouvrir ; Ctrl+S : enregistrer ; Ctrl+Maj+S : enregistrer sous ; Ctrl+W : fermer l’onglet ; Ctrl+Q : quitter
- Ctrl+Tab et Ctrl+Maj+Tab : onglet suivant et précédent
- Ctrl+Z : annuler ; Ctrl+Y ou Ctrl+Maj+Z : rétablir ; Ctrl+I : mettre en forme
- Ctrl+F : rechercher ; Ctrl+H : remplacer ; F3 et Maj+F3 : occurrence suivante et précédente
- Ctrl+Maj+X : XPath ; lorsque la barre est ouverte, F3 et Maj+F3 parcourent les résultats
- Ctrl+Maj+D : diagramme ; après un clic sur une case, F3 sélectionne son élément suivant
- Alt+Haut : remonter au parent ; Alt+Bas : ouvrir la sélection ; Alt+Maj+Haut et Alt+Maj+Bas : déplacer un élément
- F2 : renommer dans l’arbre ou modifier une cellule dans la grille ; Suppr : supprimer ; Ctrl+D : dupliquer
- F12 : aller à la cible de la référence ; Alt+Z : retour à la ligne automatique ; F1 : cette aide

Sur macOS, Cmd remplace Ctrl.

## Agents IA

Un agent comme Claude Code peut travailler sur des fichiers XML via XML Atlas grâce au protocole Model Context Protocol (MCP) :

- Sur des fichiers, sans fenêtre : `claude mcp add xml-atlas -- xml-atlas-cli mcp --root "$PWD"`.
- Dans cette fenêtre, sur les onglets ouverts : cochez « Autoriser les agents IA (MCP) » dans Fichier > Paramètres, puis exécutez `claude mcp add xml-atlas-window -- xml-atlas-cli mcp --window --root "$PWD"`. Chaque modification de l’agent est sélectionnée et décrite dans la barre d’état ; Ctrl+Z l’annule. Un agent ne peut pas fermer un onglet dont les modifications ne sont pas enregistrées.

Exécutez la commande dans le dossier où l’agent doit travailler. Un agent n’ouvre, n’enregistre et ne lit de schémas que dans les dossiers qui lui sont donnés : `--root` en lecture et en écriture, `--read-root` en lecture seule, autant de fois que nécessaire. Un onglet que vous avez ouvert, il peut l’enregistrer à son emplacement, où que se trouve le fichier.

Les agents peuvent lire les éléments, les tableaux d’éléments enfants, les lignes de texte, les occurrences trouvées, les problèmes et les résultats XPath. Ils peuvent modifier le texte, les attributs et les noms, supprimer, dupliquer, déplacer, remplacer, mettre en forme, annuler et enregistrer.

## Paramètres

Fichier > Paramètres… (Ctrl+,) réunit tous les réglages : apparence, langue et région, vues, références, schémas, mise en forme, mises à jour et agents IA. Les changements s’appliquent immédiatement. La rubrique Apparence présente un exemple de chaque thème ; cliquez sur celui de votre choix.

Le champ du haut recherche un paramètre dans toutes les rubriques, par son nom ou sa description ; Échap le vide. Un paramètre qui n’a pas sa valeur par défaut est marqué d’une barre à gauche ; faites un clic droit et choisissez « Rétablir ce paramètre » pour la lui rendre.

Dans « Langue et région », *Language / Sprache* permet de choisir l’anglais (par défaut), l’allemand, le japonais, le français, l’espagnol ou la langue du système.

## Thèmes

Un thème se compose d’un mode et d’un style. Le mode (Suivre le système, Clair ou Sombre) choisit le clair ou le sombre ; le style choisit l’apparence de chacun : XML Atlas (par défaut), Classique comme en version 1.0, Natif, ou l’un de vos fichiers de thème. Natif ressemble à votre système : Windows 11, macOS, Breeze de KDE ou Adwaita de GNOME, et reprend la couleur d’accentuation du système pour la sélection sous Windows, macOS et Linux. Il utilise aussi la police du système pour les menus, les boutons et les libellés ; le texte, l’arborescence et la grille gardent la police choisie dans Affichage > Police. Les deux se trouvent dans Affichage > Thème et dans Paramètres > Apparence.

Affichage > Thème > Enregistrer une copie de ce thème écrit le thème affiché dans un fichier du dossier des thèmes, `themes/` à côté de `settings.toml`, le choisit et ouvre le dossier. Modifiez le fichier dans un éditeur de texte : quand vous revenez à XML Atlas, il relit le fichier. Le nom du fichier est celui du style. Affichage > Thème > Ouvrir le dossier des thèmes ouvre le dossier.

Le fichier comporte une partie `[light]` (clair) et une partie `[dark]` (sombre). Chaque ligne donne une couleur par son nom, sous la forme `"#rrggbb"`, ou `"#rrggbbaa"` avec transparence :

- La fenêtre : `panel` (menus, barres d’outils, barre d’état, boîtes de dialogue), `view` (arbre, grille, volet de cellule, texte), `stripes`, `field` (champs de saisie), `separator`, `text`, `weak_text`, `button`, `button_hover`, `button_active`, `selection`, `selection_text`, `link`, `warning`, `error`.
- Le XML dans le texte, et les icônes de l’arbre : `code`, `tag`, `attribute_name`, `attribute_value`, `comment`, `punctuation`.
- Les vues : `selected_element`, `marked_item`, `marked_item_outline`, `text_selection`, `hatch` (cellules de grille absentes d’une ligne), `active_view` (le texte divisé), ainsi que `added`, `removed`, `changed` (une comparaison).

Une partie `[shape]`, commune au clair et au sombre, donne les coins et les espacements en pixels, de 0 à 24 : `corner_radius`, `window_corner_radius`, `item_spacing_x`, `item_spacing_y`, `button_padding_x` et `button_padding_y`.

Une couleur absente est celle de XML Atlas, et les nuances de la sélection suivent votre `selection`. Une ligne illisible est ignorée, et la barre d’état indique laquelle.

## Mises à jour

Une fois par jour, XML Atlas demande à GitHub la dernière version publiée. Si elle est plus récente, un avis s’affiche une fois dans la barre d’état avec un lien vers la page de téléchargement. Pour Flatpak, utilisez plutôt votre logithèque ou `flatpak update`. La requête transmet uniquement la version du programme. Rien n’est téléchargé ni installé sans un clic de votre part. Sans connexion, aucun avis ne s’affiche. Aide > Vérifier les mises à jour maintenant lance la vérification immédiatement et vous indique aussi si votre version est à jour. Pour désactiver la vérification quotidienne, ouvrez Fichier > Paramètres > Mises à jour.

Si XML Atlas a été installé à partir du `.deb`, du `.rpm`, du MSI pour l’utilisateur actuel ou du DMG, l’avis propose aussi « Télécharger et installer… ». Le paquet est enregistré dans votre dossier de téléchargement après vérification de son empreinte SHA-256 par rapport à celle publiée par GitHub. Il s’ouvre ensuite avec le programme d’installation du système, qui demande les autorisations nécessaires. Sous Linux, relancez XML Atlas une fois l’installation terminée. Sous Windows et macOS, cliquez d’abord sur « Fermer et installer… » : XML Atlas vous demande quoi faire des modifications non enregistrées, se ferme et ouvre le programme d’installation (sur macOS, faites glisser l’application dans Applications). Pour la version zip ou une installation MSI destinée à tous les utilisateurs, seul le lien est proposé. Si aucun programme d’installation ne peut ouvrir le paquet, la page de téléchargement s’ouvre à la place.

La disposition, le thème, les options des vues, la police du texte source, les options de mise en forme et les fichiers récents sont mémorisés dans `xml-atlas/settings.toml`, dans le dossier de configuration du système. La taille de la fenêtre et celle des volets le sont aussi. Affichage > Disposition > Rétablir la disposition rend aux volets leurs dimensions initiales.
