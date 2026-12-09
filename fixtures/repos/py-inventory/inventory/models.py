from dataclasses import dataclass


@dataclass
class Item:
    sku: str
    name: str
    unit_price: float


class Stock:
    """Base class: a quantity of an item."""

    def __init__(self, item: Item, quantity: int) -> None:
        self.item = item
        self.quantity = quantity

    def value(self) -> float:
        return self.item.unit_price * self.quantity


class PerishableStock(Stock):
    """Inherits from Stock; discounted when near expiry."""

    def __init__(self, item: Item, quantity: int, days_left: int) -> None:
        super().__init__(item, quantity)
        self.days_left = days_left

    def value(self) -> float:
        base = super().value()
        return base * 0.5 if self.days_left < 3 else base
