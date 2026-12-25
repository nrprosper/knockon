import { Body, Controller, Get, Param, ParseIntPipe, Post, UseGuards } from '@nestjs/common';
import { Roles } from '../../auth/decorators/roles';
import { RolesGuard } from '../../auth/guards/roles';
import { CreateUserDto as NewUser } from '../dto/createUser';
import { User } from '../entities/user';
import { UsersService } from '../services/users';

@Controller('users')
@UseGuards(RolesGuard)
export class UsersController {
  constructor(private readonly users: UsersService) {}

  @Get(':id')
  findOne(@Param('id', ParseIntPipe) id: number): User {
    return this.users.findOne(id);
  }

  @Post()
  @Roles('admin')
  create(@Body() body: NewUser): User {
    return this.users.create(body);
  }
}
