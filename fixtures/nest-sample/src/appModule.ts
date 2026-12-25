import { Module } from '@nestjs/common';
import { OrdersModule } from './modules/orders/ordersModule';
import { UsersModule } from './modules/users';

@Module({ imports: [UsersModule, OrdersModule] })
export class AppModule {}
