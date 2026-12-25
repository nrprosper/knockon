import { Module } from '@nestjs/common';
import { UsersController } from './controllers/users';
import { UsersService } from './services/users';

@Module({
  controllers: [UsersController],
  providers: [UsersService],
  exports: [UsersService],
})
export class UsersModule {}
