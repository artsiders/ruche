# Ruche

![La fenêtre de Ruche, avec des chats de démonstration](docs/ruche-claire.png)

Toutes tes instances de Claude Desktop et tous tes chats Claude Code au même endroit.
Application native et légère, en Rust et Slint : environ 20 Mo de mémoire fenêtre ouverte, 2 Mo pour l'icône.

- **Instances** : ouvrir, créer et fermer plusieurs Claude Desktop, chacun avec son compte.
- **Chats** : chercher, lire et exporter en Markdown ou en zip.
- **Sauvegardes** : automatiques et légères, avec restauration. Seul ce qui a changé est copié.

Tes données restent sur ton ordinateur. Projet indépendant, sans lien avec Anthropic ; Claude est une marque d'Anthropic.
Créé par [Salim](https://salim.altplus.dev/).

## Installer

Il faut [Claude Desktop](https://claude.ai/download). Tout se télécharge sur [ruche.altplus.dev/telecharger](https://ruche.altplus.dev/telecharger).

- **Linux** 64 bits (Ubuntu 22.04 ou plus récent, ou équivalent) : `.deb`, `.rpm` ou archive.
- **Windows** 10 ou 11, 64 bits : version bêta. L'app n'est pas encore signée, Windows peut donc afficher un avertissement.
- **macOS** : à venir.

Sous Linux, depuis le code source, avec [Rust](https://rustup.rs) :

    cargo build --release
    ./installer-linux.sh

`ruche --help` liste les commandes. Le code de la version Windows est dans la branche
[`windows`](https://github.com/artsiders/ruche/tree/windows).

## Un problème ?

Écris-moi sur [WhatsApp](https://wa.me/237677417638), par [e-mail](mailto:salim.artsider@gmail.com?subject=Ruche)
ou ouvre une [issue](https://github.com/artsiders/ruche/issues). Donne ton système, la version de Ruche et une capture si possible.

## Sauvegardes

Elles sont dans `~/claude-backups/ruche`. Les fichiers sont découpés en morceaux de 4 Mo, rangés une seule fois.
Les identifiants de connexion ne sont jamais copiés. Une restauration remet ce qui manque et ne remplace rien.
Pour relire une sauvegarde sans Ruche :

    python3 ~/claude-backups/ruche/restaurer.py SAUVEGARDE.jsonl.gz DOSSIER_VIDE

## Développer

| Dossier | Rôle |
|---|---|
| `crates/core` | Instances, chats, export, sauvegardes, réglages. Aucune interface. |
| `crates/core/src/platform` | Seule partie propre à chaque système. |
| `crates/app` | Fenêtre et commandes. |
| `crates/tray` | Icône de la barre, programme séparé et minuscule (Linux). |
| `distribution` | Archive à télécharger, compilée par GitHub (action « Version Linux »). |

    cargo test
    RUCHE_SCRIPT="wait 1500; click 440 130; shot /tmp/a.png" cargo run --profile apercu -p ruche --features headless

## Bibliothèque modifiée

`vendor/softbuffer` est softbuffer 0.4.8 (MIT ou Apache-2.0) avec un seul changement : la transparence sous Wayland, nécessaire aux coins arrondis.

## Licence

Code sous licence [MIT](LICENSE). Slint garde sa propre licence : sa version gratuite demande d'afficher
`AboutSlint`, présent dans « À propos ».
