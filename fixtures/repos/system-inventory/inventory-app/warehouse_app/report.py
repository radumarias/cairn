from inventory.stock import Stock


def low_stock(items: list[Stock], limit: int) -> list[str]:
    return [s.sku for s in items if s.count < limit]
