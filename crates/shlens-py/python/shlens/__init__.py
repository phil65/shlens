"""See what a shell command does before it runs.

```python
import shlens

flow = shlens.parse("rg -l old src | xargs sed -i 's/old/new/g'")
print(flow.render())
flow.summary()   # "search for `old`, replace `old`"
```
"""

from . import models
from ._api import Flow, parse, schema
from ._shlens import __version__
from .models import Category, Edge, Files, Graph, GraphNode, Operation, Step

__all__ = [
    "Category",
    "Edge",
    "Files",
    "Flow",
    "Graph",
    "GraphNode",
    "Operation",
    "Step",
    "__version__",
    "models",
    "parse",
    "schema",
]
