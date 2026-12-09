from inventory.cli import build_demo
from inventory.pricing import apply_tax


def test_total_with_tax_uses_build_demo():
    assert build_demo().total_with_tax() == 39.0


def test_apply_tax_default_rate():
    assert apply_tax(10.0) == 12.0
