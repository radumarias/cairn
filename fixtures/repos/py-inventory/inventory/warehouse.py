from .models import Stock
from .pricing import apply_tax


class Warehouse:
    def __init__(self) -> None:
        self._stocks: dict[str, Stock] = {}

    def add(self, stock: Stock) -> None:
        self._stocks[stock.item.sku] = stock

    def total_value(self) -> float:
        return sum(s.value() for s in self._stocks.values())

    def total_with_tax(self) -> float:
        return apply_tax(self.total_value())
