"""Harness scripts — run as modules from the ``harness/`` directory.

Once implemented, examples: ``python -m scripts.scoring``,
``python -m scripts.build_leaderboard``, ``python -m scripts.export_csv``.

The harness reads run archives and the exchange API — never the engine
(technical_document.md §1). The golden prompt and golden config live in the
root ``benchmark/`` directory, not here (see ``harness/configs/README.md``).
"""
