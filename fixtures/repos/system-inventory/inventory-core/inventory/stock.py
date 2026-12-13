from dataclasses import dataclass


@dataclass
class Stock:
    sku: str
    count: int


def restock(stock: Stock, extra: int) -> Stock:
    return Stock(stock.sku, stock.count + extra)
