"""Run with Python 3, assertions enabled. No dependencies or file writes."""
from hashlib import sha256
from pathlib import Path
import re

if not __debug__:
    raise RuntimeError("Enable assertions")
source = Path(__file__).resolve().parents[1] / "星枢底座方案_v1.3.md"
data = source.read_bytes()
if sha256(data).hexdigest() != "fed8d488b825da4ea7b13c74fdacb12ee5c01efdb670082e178127e8f7fb87a2":
    raise RuntimeError("Review changed document before running its examples")
example, = re.findall(r"~~~python\n(.*?)\n~~~", data.decode("utf8").replace("\r\n", "\n").split("## 附录 D.")[1], re.S)
model = {}
exec(compile(example, "v1.3 appendix D", "exec"), model)
budget, compete, deliveries = (model[k] for k in ("budget", "compete", "deliveries"))

# The two local checks have no shared endpoint identity.
giver = sum(budget(0, [], [20]))
receiver = sum(budget(0, [20]*3, []))
assert (giver, receiver) == (75, 145)
print("E01 unmatched local balances", giver+receiver, "physical maximum after four fees", 200-4*5)
assert budget(0, [0, 0], [0]) == (85, 0)
print("E02 idle pair costs", budget(0, [0], []), budget(0, [], [0]))

# Two alternative world snapshots per time step are insufficient for one stock.
model.update(pressure=True, drainage=True)
rate = model["rate"]
assert rate(60)+rate(60) == 110 and compete(60, [55], [55]) == [30, 30]
print("E03 candidates vs common settlement", 110, 60)
assert model["run"]([(60, 2, -1)], True) == (55, 0)
assert model["run"]([(-1, True, True)], True) == (-1, 5)
print("E04 invalid flags and negative duration", (55, 0), (-1, 5))

def split(n, *demand):
    return compete(n, *([x] for x in demand))

assert split(4, 5, 3, 1) == [2, 1, 1] and split(5, 5, 3, 1) == [3, 2, 0]
print("E05 expanding shared outlet", split(4, 5, 3, 1), split(5, 5, 3, 1))
assert split(1, 1, 1) == [1, 0]
print("E06 fixed order over 100 windows", [100*x for x in split(1, 1, 1)])
assert compete(65, [8, 47], [22]) == [46, 19] and split(65, 8, 47, 22) == [7, 40, 18]
print("E07 entitlement vs path grouping", [46, 19], [47, 18])

def serial(order):
    d = [40, 40, 40]
    for i, j in order:
        d[i], d[j] = split(40, d[i], d[j])
    return d

limits = [(0, 1), (1, 2)]
assert serial(limits) == [20, 13, 27] and serial(limits[::-1]) == [27, 13, 20]
print("E08 same network opposite order", serial(limits), serial(limits[::-1]), "feasible", [27, 13, 27])
g = deliveries([1, 1, 1, 6, 6], [10])[-1]
assert g == (1, 1, 1, 4, 3)
print("E09 continuous delivery below lower quota", g, "fifth quota", 10*6//15)
assert deliveries([1, 1], [10])[-1] == (5, 5)
print("E10 ten independent contracts vs one", [10*x for x in deliveries([1, 1], [1])[0]], [5, 5])

# Illustrative constructions below do not call the original model.
assert 75//5 == 15 and (75+60)//15 == 9
print("E11 five-point local stubs with unbounded remote service", 15, "vs", 9)
assert 20*99//100 == 19 and 2*(10*99//100) == 18
print("E12 equal gross flow split across lines", 19, 18)
assert 3*5+3*20 == 75
print("E13 simultaneous loss from one supplier with three paired lines", 60)
print("E14 relay gain as percent of tier capacity", 100*45/100, round(100*114/3500, 2))
repeated = [100*x for x in split(1, 2, 1)]
assert repeated == [100, 0] and split(100, 200, 100) == [67, 33]
print("E15 starvation without any ties", repeated, "single pool", [67, 33])
assert split(10, 5, 5) == [5, 5] and split(10, 10, 5) == [7, 3]
print("E16 oversizing an upstream bid with downstream cap 5", [5, 5], [5, 3])
