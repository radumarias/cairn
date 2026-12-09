from .models import Item, PerishableStock, Stock
from .warehouse import Warehouse


def build_demo() -> Warehouse:
    wh = Warehouse()
    wh.add(Stock(Item("A1", "bolt", 0.25), 100))
    wh.add(PerishableStock(Item("M1", "milk", 1.5), 10, 2))
    return wh


def main() -> None:
    print(build_demo().total_with_tax())


if __name__ == "__main__":
    main()
